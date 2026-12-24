# Design: bounded eviction for fetched partial blobs (#2262)

Date: 2026-12-13. Status: active implementation record for task 13410, lane code-g.

## Request and intent

Complete the remaining #2262 acceptance after holder discovery, blob-gate wiring, and the multi-provider fetch predecessor landed. Under store pressure, fetched blob content should be evicted least-recently-used, while a public world server must not silently lose its world's only known copy. Keep the existing blob gate and LIST 8 range-serving limits authoritative.

## Initial approach

- Find the narrowest existing store/serve seam that can track and evict fetched content without changing content-addressed identity or deleting operator-owned uploads.
- Make LRU eligibility explicit: only fetched/cache-eligible blobs may be evicted; public-server content that is the only known copy is retained.
- Surface any retained-over-cap public-world content through the existing operator configuration/status path rather than silently deleting it or claiming the limit was met.
- Add a failing-first deterministic test at the public store/eviction interface: under an imposed capacity, the least-recent eligible fetched item is evicted, while a public world's only-known blob survives and the operator-visible result names why it was retained.

## Decisions and constraints

- Reuse the existing holder-discovery table and blob gate; do not add a second discovery source or weaken membership checks.
- Do not evict named/operator-owned content as a side effect of cache pressure.
- Do not claim that a public world's copy is safe to evict based only on local age. The protection decision must use the repository's current holder knowledge and fail conservatively when that knowledge is unavailable.
- The specific store adapter, capacity trigger, and status representation are to follow the existing code seams discovered before implementation; no new storage format or production default is assumed until that inspection is complete.

## Verification oracle

Given a deterministic fetch/access sequence and a configured finite cache capacity, the oldest eligible fetched blob is selected for eviction. A blob referenced by a public world and known to be the only holder remains available; status/configuration reports the retained-over-cap condition. Tests also preserve the existing member-only blob-gate refusal and range-budget behavior.

## References

- Issue [#2262](https://github.com/developing-today/code/issues/2262)
- Follow-up A [#2260](https://github.com/developing-today/code/issues/2260)
- Follow-up B [#2261](https://github.com/developing-today/code/issues/2261)
- Merged partial-holder implementation/test PR [#20344](https://github.com/developing-today/code/pull/20344)

---

## 2026-12-13T05-06-00Z Decision: use Iroh GC and protect world-referenced content conservatively

### Discovery

`FsStore::load` currently uses Iroh's default options with GC disabled. Iroh exposes an `FsStore::Options.gc` hook (`GcConfig::add_protected`) that adds hashes to the mark set before its sweep; ordinary Iroh tags remain roots. The serving path can provide the current blob-reference fold through `RefreshingWorlds`.

The `ProviderTable`/`HolderAnnouncement` types are present, and #16661 adds held-range wire summaries, but current `main` has no runtime call site for either type: a repository-wide search finds them only in their definitions/tests and one manually-applied test fixture. Thus the runtime cannot yet prove that a public-world blob has another current holder.

### Decision

- Configure LRU collection only when an explicit fetched-blob capacity is set; the default remains no collection, preserving existing stores and deployments.
- Use the Iroh GC protection callback as the store seam. Keep ordinary tags live; among untagged content not referenced by any world, retain the most-recently-used hashes within the configured byte cap and sweep the rest.
- Until the public holder table is wired at runtime, treat every hash referenced by the serving world's current blob-gate index as protected, not just hashes already proven to be a sole copy. This deliberately over-protects referenced private/public content rather than guessing about replicas. Report protected-over-cap bytes/count in the `serve` status/log path so the operator can see when the configured cache cap is not met.
- If the blob-gate reference snapshot is unavailable or fails to read, abort that collection cycle. Never turn missing protection data into an empty set.

### Verification

A deterministic planner oracle checks the configured byte cap and least-recently-used ordering; an Iroh-store integration oracle confirms eligible untagged blobs are swept, tagged and world-referenced blobs survive, and over-cap world-protected content is reported. A missing reference snapshot must abort rather than sweep.

---

## 2026-12-13T06-20-00Z Clarification: snapshot and accounting boundaries

- Each GC pass takes one immutable `RefreshingWorlds` snapshot before scanning blobs. A concurrent refresh cannot remove a reference between per-hash checks and the sweep.
- The byte cap applies only to untagged cache candidates. Iroh tags and temporary tags remain roots, and their bytes are intentionally outside this cache-cap accounting; status text says so.
- The live holder table is not integrated into this serve path. Protecting all world-referenced content (including redundant or private references) is the deliberate conservative fallback until a live provider snapshot can prove a copy redundant.
