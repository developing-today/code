# Pinned-quote branching fixture — specification (IDEA-0317)

Created: 2026-12-12 · Lane 1937-E · Issue: developing-today/code#22375 · Inventory: IDEA-0317
Source: `pkgs/id/book/research/research-provenance.md`
Depends on: #9129 versioning, reference representation.
Unblocks: quotation and annotation features.

## Statement (from the inventory, verbatim)

"A quote pinned to revision A at scalar offsets [4,8) must still read
\"kite\" after two disconnected editors fork B and C, and must never be
silently retargeted when offsets or text matching would select different
content in a successor."

## The fixture (the contract this slice fixes)

**Setup.** A document at revision A contains, at scalar offsets [4, 8),
the text `kite`. A quote object pins: the document's typed logical ID,
revision A, and the offset range [4, 8).

**Fork.** Two editors, disconnected from each other, each fork A: editor 1
produces successor B, editor 2 produces successor C. The forks edit
arbitrarily — including text before, inside, and after the pinned range —
so that in at least one successor the offsets [4, 8) select different
text, and text matching for `kite` would find a different (or no) span.

**Assertions.**

1. **The pin reads the pinned revision.** Resolving the quote against the
   forked history returns `kite` — the content of revision A at [4, 8) —
   regardless of which successor is currently checked out. A pin is a
   reference to a revision, not a floating search.
2. **No silent retargeting.** No code path may re-express the pin against
   B or C by offset or by text match without an explicit, recorded
   retarget operation. If a surface offers "the same quote in the current
   revision", it does so as a new, visibly distinct reference; the
   original pin is untouched.
3. **Retargeting, when explicit, is checkable.** An explicit retarget
   records source revision, target revision, and the resolution rule
   used, and fails loudly when the rule cannot select exactly one span
   in the target — ambiguity is an error, never a guess.
4. **Forks do not invalidate pins.** Neither fork, nor a later merge of
   B and C, changes what the pin resolves to. Merge outcomes affect the
   merged revision's content only.

## Why this fixture is the test oracle

Every quotation/annotation feature built on pinned references inherits
these four properties or inherits the failure mode the statement names:
a quote that quietly reads different words after a fork is a provenance
bug that no amount of UI polish repairs. The fixture is deliberately
minimal — one word, two forks — so a failure localises to the reference
representation, not to fixture complexity.

## Implementation steps

1. Encode the fixture as a versioned test fixture in the provenance test
   suite: revisions A, B, C as data, the pin as data, assertions 1–4 as
   the test body.
2. Run it against the #9129 versioning/reference implementation; any
   assertion failure files as a defect against the reference
   representation, not against the fixture.
3. Extend — do not modify — the fixture for merge cases (assertion 4)
   once the base case passes.

## Verification

This document plus the IDEA-0317 inventory update land in one PR
referencing #22375. The inventory entry is updated in the same pass, per
the issue's acceptance sketch.
