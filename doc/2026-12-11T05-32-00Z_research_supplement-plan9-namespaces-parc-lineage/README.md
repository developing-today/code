# Research Supplement: Plan 9 Per-Process Namespaces & PARC Live Inspectability (Track A §3 & §5.4–5.5)

- **Annotates (frozen record)**: `doc/2026-12-02T19-30-00Z_research_track-a-history-prior-art/README.md` (§3 _Xerox PARC: Live, Inspectable, User-Programmable Computing_ & §5.4–5.5 _Plan 9 Per-Process Namespaces Applied to ID_)
- **Tracking**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Cells covered**: `A4` (Plan 9 private per-process name spaces & `bind`/`mount` composition), `A5` (9P uniform file-protocol synthesis for Track B/D resources), `A6` (Smalltalk/Pharo live object inspection vs. ID's pure-functional confinement)
- **Audit date**: `2026-12-11` (all external primary URLs verified live HTTP 200)

## 1. Purpose & Non-Duplication Boundary

Track A §5.5 evaluated Plan 9's per-process namespaces for Track D capability composition and Track B storage abstraction, and §3 evaluated Xerox PARC's Smalltalk/Interlisp live environments. This supplement anchors both evaluations in [Plan 9 from Bell Labs](https://9p.io/plan9/), Rob Pike et al.'s [The Use of Name Spaces in Plan 9](https://9p.io/sys/doc/names.html) and [Plan 9 from Bell Labs overview](https://9p.io/sys/doc/9.html), and modern Smalltalk lineage ([Pharo](https://pharo.org/)).

## 2. Plan 9 Per-Process Namespaces & Capability Confinement (`A4`–`A5`)

In [The Use of Name Spaces in Plan 9](https://9p.io/sys/doc/names.html) and [Plan 9 from Bell Labs](https://9p.io/sys/doc/9.html), every process sees a private, dynamically constructed hierarchical name space assembled via `bind`, `mount`, and `unmount` over a single uniform RPC protocol (**9P**):

| Plan 9 Primitive                         | Mechanism                                                                                               | Direct Mapping to `id` (Track B + Track D)                                                                                                                         |
| ---------------------------------------- | ------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| Per-process private name space           | Child processes inherit or fork a tailored view of mounted servers without global root paths            | Per-world capability namespace: a Roc world sees only the Track B subgraphs, asset slots, and companion mounts explicitly bound into its `app.toml` capability set |
| Union directories (`MBEFORE` / `MAFTER`) | Layer read-only defaults under writable local overlays                                                  | User-supplied asset-slot overrides (`IDEA-0450`) and community `.ftl` translation overlays layered over immutable world defaults                                   |
| Everything-is-a-9P-server                | Network stacks, window systems (`rio`), and synthetic devices expose uniform read/write/walk operations | Uniform `ID-ENV/1` capability handles: local blobs, remote Iroh peers, and synthetic clock/RNG test doubles share identical typed interfaces                       |

- **Where `id` Diverges from Plan 9**: Plan 9's 9P paths are still string-addressed within a process's private table, whereas `id` strengthens this with **content-addressed `BLAKE3` handles** and **unforgeable typed capabilities** (Track C/D) so a guest cannot construct ambient path strings to probe unmounted resources.

## 3. PARC / Smalltalk Live Inspectability Without Mutable Image Drift (`A6`)

Modern Smalltalk environments like [Pharo](https://pharo.org/) inherit Xerox PARC's greatest ergonomic strength: any running object, UI morph, or message send can be inspected, modified, and re-evaluated live inside the running image. However, mutable monolithic images historically suffered from **irreproducible state drift** ("it works in my image, not yours").

- **ID's Synthesis**: Preserve PARC-style live inspection (inspecting Track B graph nodes, `Ui.roc` semantic trees, and `IDEA-0456` journal timelines in real time) while keeping world code pure and state strictly journaled. Edits produce explicit, replayable Track B commits or remixed world manifests rather than untraceable in-memory image mutations.

## 4. Primary Sources (Verified Live 2026-12-11)

- [Plan 9 from Bell Labs — Official Archive](https://9p.io/plan9/)
- [Rob Pike et al. — The Use of Name Spaces in Plan 9](https://9p.io/sys/doc/names.html)
- [Rob Pike et al. — Plan 9 from Bell Labs (Design Paper)](https://9p.io/sys/doc/9.html)
- [Pharo — Pure Object-Oriented Live Programming Environment](https://pharo.org/)
