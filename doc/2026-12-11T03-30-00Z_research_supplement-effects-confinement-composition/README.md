# Algebraic Effects, Capability Confinement & Composition Precedents

- **Date**: `2026-12-11`
- **Annotates**: `doc/2026-12-02T19-30-00Z_research_track-g-purity-reproducibility-taxonomy/README.md` — §4 (Formal Reconciliation & Composition Proofs with Landed `id-caps`: `Embed` vs. `Integrate`, Purity Product Lattice $\mathcal{L}$, Theorem 1 & Theorem 2)
- **Tracking**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Provenance**: All external primary source URLs live-verified HTTP 200 on `2026-12-11`. Frozen Phase 1 track documents are never edited; this supplement adds sourced language/capability foundations and concrete ID design annotations (`G4`–`G6`).

## 1. Row-Polymorphic Effects, Content-Addressed Abilities & Platform Purity

Track G §4 formalizes ID's purity lattice $\mathcal{L} = (\mathcal{P}_{\text{lvl}}, \preceq) \times (\mathcal{P}(\mathcal{E}), \subseteq) \times (\mathcal{B}_{\text{cert}}, \preceq)$ and proves why `Integrate` ($A \bowtie B$) must take the lattice join $\Pi(A) \sqcup \Pi(B)$ while `Embed` ($A \triangleright B$) preserves $A$'s self-purity only under strict host-enforced non-interference:

- **[Koka Book — Effect Types](https://koka-lang.github.io/koka/doc/book.html)**: Models side effects as extensible effect rows (`total`, `exn`, `div`, `st<h>`, `io`) that compose as a join-semilattice under direct function calls, while **effect masking** (`runST`-style local state encapsulation) proves when an internal effect is unobservable to an enclosing pure caller. In Track G, `Embed` ($A \triangleright B$) is the host-enforced runtime analogue of effect masking: $B$'s `L4`/`L5` effects remain unobservable to $A$ only when $A$ holds strictly opaque slot handles and shares no mutable journal/KV or return-value channel with $B$.
- **[Unison — The Big Idea](https://www.unison-lang.org/docs/the-big-idea/)**: Identifies definitions by the cryptographic hash of their syntax tree rather than mutable names and tracks effects explicitly via algebraic **abilities**. Decoupling code identity (`module_cid`) from mutable names guarantees that an `Integrate` dependency graph's certified purity cannot be silently altered by an upstream package rename or mutable tag move.
- **[Roc — Functional Purity](https://www.roc-lang.org/functional)**: Enforces semantic immutability and isolates all I/O inside a single host **platform** per app, making compile-time purity auditing (`platform-pure.roc`) clean for Roc guests—while Track G §4 rightly notes that polyglot Wasm guests still require host-level `id-caps` ledger enforcement because the host cannot trust arbitrary Wasm compilers' type systems.

## 2. Object-Capability Confinement & Defensive Consistency

Mark S. Miller's [_Robust Composition: Towards a Unified Approach to Access Control and Concurrency Control_ (2006)](https://papers.agoric.com/papers/robust-composition/full-text/) formalizes the exact boundary conditions that separate sound `Embed` isolation from covert/legitimate leaks:

- **Authority vs. Permission**: Holding a capability confers _permission_, whereas _authority_ is the transitive closure of effects a component can cause via any object it can reach. Under `Integrate`, authority composes transitively ($\bigsqcup_{v \in \text{Reach}(u)} \Pi(v)$); under `Embed`, the host breaks the reachability graph by denying $A$ any data path to or from $B$'s `Store`.
- **Defensive Consistency**: A component is defensively consistent if it continues to uphold its own invariants for well-behaved clients even when other clients sharing the same host behave maliciously. For ID's `layout` meta-app (`L1`) embedding an untrusted `html-viewer` (`L5`), defensive consistency requires **isolated `CapLedger`s, isolated fuel/memory budgets, and host-routed input** so $B$ cannot exhaust $A$'s fuel or probe $A$'s state via resize/timing side channels.

## 3. Concrete ID Design Annotations (`G4`–`G6`)

- **G4 — Enforce fail-closed closure $\nu$ on every dynamic or wildcard capability (`<unknown>`, `*`)**: Whenever any `Integrate` edge references an unpinned target world or uncertified dynamic capability string, normalize immediately to $\top_{\mathcal{L}}$ (`UnscopedImpure`) so callers never see a falsely pure badge.
- **G5 — Audit `Embed` host boundaries against all three Lampson/Miller channel classes**: In `composition_purity.rs` and `roc-web-wasm/web/embed.mjs`, verify that `Embed` blocks (a) storage channels (disjoint journals/KV/Shadow DOM), (b) legitimate introspection channels (opaque `{slot_id, rect}` handles only, zero return values from $B$ to $A$), and (c) coarse resource-exhaustion channels (separate per-slot fuel and memory caps).
- **G6 — Bind `Integrate` certification to content hashes (`module_cid`), never mutable registry names**: Mirror Unison's hash-addressed identity so upgrading a transitive dependency triggers re-evaluation of `library_gate` (`transitive_requirements <= world_requested`) and `cap_diff` pre-flight disclosure automatically.

## 4. Verified Primary Sources

- The Koka Programming Language Book (Effect Types & Masking): <https://koka-lang.github.io/koka/doc/book.html>
- Unison Language — The Big Idea (Content-Addressed Code & Abilities): <https://www.unison-lang.org/docs/the-big-idea/>
- Roc Language — Functional Design & Platforms: <https://www.roc-lang.org/functional>
- Mark S. Miller (2006), _Robust Composition_ (Full Text): <https://papers.agoric.com/papers/robust-composition/full-text/>
