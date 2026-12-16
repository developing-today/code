# Research Supplement: LambdaMOO, Lucasfilm's Habitat & Inform/Glk Semantic I/O (Track A §1.3–1.4 & §5.7)

- **Annotates (frozen record)**: `doc/2026-12-02T19-30-00Z_research_track-a-history-prior-art/README.md` (§1.3 _MUDs and MOOs: LambdaMOO_, §1.4 _Lucasfilm's Habitat_ & §5.7 _Inform and Twine_)
- **Tracking**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Cells covered**: `A7` (LambdaMOO in-world programmability, quotas & governance), `A8` (Lucasfilm's Habitat client/host authority boundary & emergent social design), `A9` (Inform & Glk portable semantic I/O abstraction)
- **Audit date**: `2026-12-11` (all external primary URLs verified live HTTP 200)

## 1. Purpose & Non-Duplication Boundary

Track A §1.3–1.4 and §5.7 surveyed how early programmable social worlds solved user-authored extensions, low-bandwidth rendering, and cross-platform text/semantic I/O. This supplement ties those architectural lessons directly to primary sources: [LambdaMOO](https://github.com/wrog/lambdamoo), Chip Morningstar & F. Randall Farmer's [The Lessons of Lucasfilm's Habitat](https://web.stanford.edu/class/history34q/readings/Virtual_Worlds/LucasfilmHabitat.html), [Inform](https://ganelson.github.io/inform-website/), and Andrew Plotkin's [Glk Portable I/O Specification](https://www.eblong.com/zarf/glk/).

## 2. LambdaMOO: In-World Programmability & Quota Enforcement (`A7`)

[LambdaMOO](https://github.com/wrog/lambdamoo) pioneered a multi-user persistent object database where ordinary players could author rooms, verbs, and gadgets live inside the running world, bounded by:

- **Tick & Byte Quotas**: Every verb invocation runs under a strict execution tick budget (preventing infinite loops from stalling the shared server) and per-player object/byte quotas (preventing storage exhaustion). This directly prefigures `id`'s `QuotaCap` (Track I §4.3) and deterministic Wasm fuel metering.
- **Permission Pitfall to Avoid**: LambdaMOO relied on ambient wizard bits (`wizard` flag) and caller-identity checks (`caller_perms()`), which caused classic confused-deputy vulnerabilities when privileged verbs called player-authored code. `id` replaces ambient wizard privileges with explicit, attenuated object capabilities (Track C).

## 3. Lucasfilm's Habitat: Thin Clients, Authoritative State & Emergent Governance (`A8`)

In [The Lessons of Lucasfilm's Habitat](https://web.stanford.edu/class/history34q/readings/Virtual_Worlds/LucasfilmHabitat.html) (1990), Morningstar and Farmer documented running a graphical multi-user world over 300–1200 baud Commodore 64 modems:

1. **Client-Side Asset Caching + Compact Semantic Deltas**: Because bandwidth was severely constrained, Habitat pushed art/animation resources to local storage and transmitted compact object-state messages over the wire — the exact architectural ancestor of `id`'s Track B content-addressed asset slots + `ID-ENV/1` delta streams.
2. **Design for Emergence Over Central Scripting**: Attempting to centrally choreograph every social interaction failed; providing composable, low-level world primitives (ownership, messaging, transferable tokens) enabled communities to build their own games, newspapers, and courts.

## 4. Inform & Glk: Portable Semantic I/O Across Decades (`A9`)

[Inform](https://ganelson.github.io/inform-website/) compiles authored worlds to portable virtual machines (Z-machine / Glulx) whose host I/O is mediated by Andrew Plotkin's [Glk specification](https://www.eblong.com/zarf/glk/):

- **Semantic Windows & Streams Instead of Raw Pixels**: Glk abstracts text buffers, grid windows, hyperlinks, sound channels, and file prompts behind a narrow, platform-independent C/VM API. As a result, worlds written decades ago run unmodified on terminals, screen readers, web browsers, and mobile apps.
- **Direct Lesson for `Ui.roc` + `id-render`**: Keeping `Ui.roc` strictly semantic (rather than leaking CSS/DOM or raw terminal escape codes into world logic) is what guarantees multi-platform rendering and multi-decade world longevity (Track I §5 & §10).

## 5. Primary Sources (Verified Live 2026-12-11)

- [LambdaMOO Server Repository](https://github.com/wrog/lambdamoo)
- [Chip Morningstar & F. Randall Farmer — The Lessons of Lucasfilm's Habitat](https://web.stanford.edu/class/history34q/readings/Virtual_Worlds/LucasfilmHabitat.html)
- [Inform — Interactive Fiction Design System](https://ganelson.github.io/inform-website/)
- [Glk — A Portable Interface Standard for Interactive Fiction](https://www.eblong.com/zarf/glk/)
