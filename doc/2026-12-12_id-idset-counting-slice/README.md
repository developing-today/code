# ID-set counting slice — design (IDEA-0307)

Created: 2026-12-12 · Lane 1937-E · Issue: developing-today/code#22364 · Inventory: IDEA-0307
Source: `pkgs/id/crates/id-events/src/idset.rs:61` · Spec routing: §9 item 4
(counting), following §9 item 2 (expansion, landed). Depends on: idset
expansion (landed). Unblocks: set-size queries for routing decisions.

## Statement

ID-set expansion is wired to the membership layer, but counting is
deliberately absent: no surface can ask "how many IDs does this set denote?"
without expanding it. For large sets that expansion is the cost the routing
layer is trying to avoid. This slice specifies counting as a first-class
operation over the same representation expansion already uses.

## Semantics (the decisions this slice fixes)

1. **Count is exact, or it refuses.** The counting operation returns the
   exact cardinality of the denoted set. There is no approximate mode in
   this slice; an approximation, if ever wanted, is a separate operation
   with its own name, so no caller can mistake an estimate for a count.
2. **Count agrees with expansion by construction.** For every set `s`,
   `count(s) == len(expand(s))`. This is the slice's governing invariant
   and its primary test oracle: property tests generate sets across every
   representation case (literal runs, ranges, nested unions) and check the
   two computations agree.
3. **Counting never materialises the set.** The implementation walks the
   compressed representation — summing run lengths and range widths — in
   time proportional to the representation size, not the cardinality.
   Overlapping members between union branches are counted once: the walk
   operates on the normalised (disjoint, sorted) form expansion already
   produces, so overlap handling is inherited, not re-implemented.
4. **Overflow is an error, not a wrap.** Cardinalities accumulate in a
   checked counter; overflow returns an explicit error. A wrapped count
   presented to a routing decision is worse than no count.
5. **Empty and singleton are ordinary.** No special cases at the call site:
   the empty set counts 0, and the walk handles it through the same path
   as every other set.

## Implementation steps

1. Add `count` beside the expansion entry point in `idset.rs`, operating on
   the normalised representation.
2. Wire the membership layer's set-size query to `count`; no caller expands
   a set solely to measure it after this slice.
3. Property tests per decision 2, plus boundary tests: empty set, full
   range, nested union with heavy overlap, and a set whose cardinality
   overflows the counter (expect the explicit error).

## Verification

This document plus the IDEA-0307 inventory update land in one PR referencing
#22364. The inventory entry is updated in the same pass, per the issue's
acceptance sketch.

## Implementation (2026-12-12 · lane 0152-E)

The steps above landed in the PR referencing #22364 that carries this
addendum:

1. `count_set` beside `expand_set` in
   `pkgs/id/crates/id-events/src/idset/view.rs`: exact-or-refuse over
   the same `ExpandedWriters` evaluation expansion produces, so
   decision 2's invariant (count == len(expand)) holds by construction.
   A public admission returns `CountError::PublicAdmission` (a public
   exclusion still counts exactly 0); accumulation goes through a
   checked counter, overflow returning `CountError::Overflow`
   (decision 4). The representation this codebase expands is the entry
   list plus pinned group snapshots — not literal runs/ranges — so
   decision 3's walk is over entries and snapshots, and overlap is
   deduplicated by the same admitted/excluded sets the projection
   already computes.
2. `Expander::count` / `Expander::count_retro` in
   `idset/expand.rs`: the membership layer's set-size query, evaluated
   over the same §4.5-cached frontier-pinned snapshots as `expand`
   (shared `snapshots` helper); public admission maps to the existing
   `ExpandError::PublicEntry` refusal, overflow to
   `ExpandError::CountOverflow`.
3. Tests naming their oracle: the `prop_count_agrees_with_expansion`
   property test (oracle: `expand_set` materialisation) plus boundary
   tests — empty set, singleton, key/group overlap counted once,
   exclusions winning, public refused, public-exclusion zero, retro
   narrowing, missing snapshot, and the checked counter's overflow
   refusal at `u64::MAX`.

IDEA-0307 inventory status moves to `landed` in the same PR.
