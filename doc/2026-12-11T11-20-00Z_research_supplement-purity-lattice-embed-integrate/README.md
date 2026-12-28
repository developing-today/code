# Supplement — Purity Product Lattice Composition: `Integrate` vs. `Embed` Soundness and Fail-Closed Top

- **Programme:** ID Research Fan-Out (`developing-today/code#18437`) — research-supplement workstream, tracked by `developing-today/code#21513` (under `developing-today/code#20785`)
- **Annotates:** Track G record, §2.1 & §4.1–4.4 — [`doc/2026-12-02T19-30-00Z_research_track-g-purity-reproducibility-taxonomy/README.md`](../2026-12-02T19-30-00Z_research_track-g-purity-reproducibility-taxonomy/README.md)
- **Cells covered:** `G16`–`G18` (batch `21513-b14`)
- **Date (UTC):** `2026-12-11`
- **Method & citation discipline:** Every external claim cites a live-verified primary specification or canonical reference URL (all URLs in §6 verified HTTP 200 on `2026-12-11`). Inference is marked as inference. Strictly additive: edits no frozen track record, changes no inventory status, closes nothing.

## 1. Why this supplement exists

Track G §4 introduces a formal purity product lattice $\mathcal{L}$ with a fail-closed top element ($ op$) and proves two crucial composition results: **Theorem 1 (`Integrate`: $A owtie B$)** and **Theorem 2 (`Embed`: $A riangleright B$)**, refuting both naive `max(A, B)` and naive "embedding isolates everything". Grounding these lattice laws in **order theory**, **SafeHaskell**, **Koka algebraic effects**, **Roc platforms**, and **Information Flow Control (IFC)** makes the admission rules concrete and auditable for `id-caps`.

## 2. Order-theoretic & language-design precedents

### Join-semilattices and fail-closed $ op$ (source S4)

- A bounded lattice $(\mathcal{L}, \sqsubseteq, \sqcup, ot, op)$ guarantees that every pair of elements $(a, b)$ has a unique least upper bound $a \sqcup b$ (join), with $ot$ representing pure deterministic computation and $ op$ representing **untrusted / unknown / fail-closed** (source S4).
- **Soundness invariant:** Whenever a provider, capability, or foreign module lacks a verified purity annotation, the evaluator MUST assign $ op$ rather than guessing an intermediate level. Because $x \sqcup op = op$, unknown effects poison any composition until explicitly audited or sandboxed.

### SafeHaskell trust inference (source S1)

- **SafeHaskell (GHC, source S1)** classifies modules into `Safe`, `Trustworthy` (audited boundary wrapping unsafe primitives), and `Unsafe`. Importing an `Unsafe` module into a `Safe` module is a compile-time error — mirroring Track G's `Integrate` join where an impure dependency cannot silently hide inside a pure-declared app.

### Koka row-polymorphic effects & Roc platforms (sources S2, S5)

- **Koka (source S2)** tracks side effects (`div`, `exn`, `ndet`, `io`) directly in function type signatures via effect rows; composing two functions computes the row union (join) of their effects, and only an explicit **effect handler** can discharge an effect.
- **Roc platforms (source S5)** push all I/O and effectful primitives into the host platform, keeping application code strictly pure except where it returns effectful `Task`s to the host. **ID mapping:** A pure ID app can only become impure through explicit host-platform capabilities, making static purity classification checkable from `app.toml` + imports alone.

## 3. Why `Embed` ($A riangleright B$) is neither naive `max` nor naive isolation (source S3)

Information Flow Control theory (source S3) explains why Track G Theorem 2 rejects both oversimplifications when a host app $A$ embeds a child widget/world $B$:

- **Why naive isolation fails:** Even if $B$ runs in a separate sandbox without direct access to $A$'s memory, if $A$ passes secret graph state into $B$'s props and $B$ holds network egress (`L5`/`L6`), $B$ can exfiltrate $A$'s secrets. Likewise, if $A$'s state transitions depend on $B$'s nondeterministic output, $A$ loses deterministic replay (`L1`/`L2`).
- **Why naive `max(A, B)` is overly pessimistic:** If $A$ embeds $B$ strictly as a **read-only visual viewport** with **zero private data passed from $A$ to $B$** and **zero return values from $B$ feeding back into $A$'s state reducer**, then $A$'s own state transitions remain deterministic and replayable even while $B$ performs live network I/O inside its own isolated pane.
- **Exact soundness rule for `id-caps`:** Distinguish **data-coupled `Embed`** (which joins purity across the coupled channel) from **viewport-only `Embed`** (which preserves $A$'s reducer purity while still surfacing $B$'s network/storage capabilities in the user's pre-flight disclosure).

## 4. Composition Summary Matrix

| Composition Mode                                        | Data Flow                         | Resulting Reducer Purity           | User Capability Disclosure                  |
| ------------------------------------------------------- | --------------------------------- | ---------------------------------- | ------------------------------------------- |
| `Integrate` ($A owtie B$)                               | Bidirectional shared state/calls  | $P(A) \sqcup P(B)$ (join, S4)      | Union of $A$ and $B$ caps                   |
| Data-coupled `Embed` ($A riangleright_{ ext{data}} B$)  | $A o B$ secrets or $B o A$ events | $P(A) \sqcup P(B)$ (IFC taint, S3) | Union + explicit exfiltration warning       |
| Viewport-only `Embed` ($A riangleright_{ ext{view}} B$) | Isolated pane; no state coupling  | Preserves $P(A)$ for $A$'s reducer | Discloses $B$'s caps in separate pane badge |
| Unknown / unannotated provider                          | Any                               | Fail-closed $ op$ (S1, S4)         | Rejected unless explicitly waived           |

## 5. Verified Primary Sources

- **S1:** GHC User's Guide, _Safe Haskell_ — <https://ghc.gitlab.haskell.org/ghc/doc/users_guide/exts/safe_haskell.html>
- **S2:** Microsoft Research / Daan Leijen, _The Koka Programming Language (Effect Types & Handlers)_ — <https://koka-lang.github.io/koka/doc/book.html>
- **S3:** Wikipedia, _Information Flow (Security & Lattice Models)_ — <https://en.wikipedia.org/wiki/Information_flow_(information_theory)>
- **S4:** Wikipedia, _Lattice (Order Theory — Bounded Join-Semilattices)_ — <https://en.wikipedia.org/wiki/Lattice_(order)>
- **S5:** Roc Language Documentation, _Platforms and Applications_ — <https://www.roc-lang.org/docs/stable/langref/platforms/>
  Track G §4 introduces a formal purity product lattice $\mathcal{L}$ with a fail-closed top element ($ op$) and proves two crucial composition results: **Theorem 1 (`Integrate`: $A owtie B$)** and **Theorem 2 (`Embed`: $A riangleright B$)**, refuting both naive `max(A, B)` and naive "embedding isolates everything". Grounding these lattice laws in **order theory**, **SafeHaskell**, **Koka algebraic effects**, **Roc platforms**, and **Information Flow Control (IFC)** makes the admission rules concrete and auditable for `id-caps`.

### Join-semilattices and fail-closed $ op$ (source S4)

- A bounded lattice $(\mathcal{L}, \sqsubseteq, \sqcup, ot, op)$ guarantees that every pair of elements $(a, b)$ has a unique least upper bound $a \sqcup b$ (join), with $ot$ representing pure deterministic computation and $ op$ representing **untrusted / unknown / fail-closed** (source S4).
- **Soundness invariant:** Whenever a provider, capability, or foreign module lacks a verified purity annotation, the evaluator MUST assign $ op$ rather than guessing an intermediate level. Because $x \sqcup op = op$, unknown effects poison any composition until explicitly audited or sandboxed.

## 3. Why `Embed` ($A riangleright B$) is neither naive `max` nor naive isolation (source S3)

| Composition Mode                                        | Data Flow                         | Resulting Reducer Purity           | User Capability Disclosure                  |
| ------------------------------------------------------- | --------------------------------- | ---------------------------------- | ------------------------------------------- |
| `Integrate` ($A owtie B$)                               | Bidirectional shared state/calls  | $P(A) \sqcup P(B)$ (join, S4)      | Union of $A$ and $B$ caps                   |
| Data-coupled `Embed` ($A riangleright_{ ext{data}} B$)  | $A o B$ secrets or $B o A$ events | $P(A) \sqcup P(B)$ (IFC taint, S3) | Union + explicit exfiltration warning       |
| Viewport-only `Embed` ($A riangleright_{ ext{view}} B$) | Isolated pane; no state coupling  | Preserves $P(A)$ for $A$'s reducer | Discloses $B$'s caps in separate pane badge |
| Unknown / unannotated provider                          | Any                               | Fail-closed $ op$ (S1, S4)         | Rejected unless explicitly waived           |

- **S1:** GHC User's Guide, _Safe Haskell_ — <https://ghc.gitlab.haskell.org/ghc/doc/users_guide/exts/safe_haskell.html>
- **S2:** Microsoft Research / Daan Leijen, _The Koka Programming Language (Effect Types & Handlers)_ — <https://koka-lang.github.io/koka/doc/book.html>
- **S3:** Wikipedia, _Information Flow (Security & Lattice Models)_ — <https://en.wikipedia.org/wiki/Information_flow_(information_theory)>
- **S4:** Wikipedia, _Lattice (Order Theory — Bounded Join-Semilattices)_ — <https://en.wikipedia.org/wiki/Lattice_(order)>
- **S5:** Roc Language Documentation, _Platforms and Applications_ — <https://www.roc-lang.org/docs/stable/langref/platforms/>
