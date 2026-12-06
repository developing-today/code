# Design: signed world and app listings (#18855, IDEA-0512)

Status: decided for the first slice. Parent: #18437 (ID research fan-out, Phase 2). Source gap: `pkgs/id/book/research/research-gaps.md`, Track I section 5.

## The question

#18855 asks for signed, content-addressed listing records for world and app discovery, with a rule that a private world's listing leaks nothing to a non-member. Lane 1811-B-MO's scoping verdict on the issue named two decisions that had to come before any code:

1. Is a listing a new signed record type, or a view over the signed records that already exist?
2. How is the private-world rule expressed: a visibility field on the record, or absence?

## What already exists on main

- **Announcement** (`id-sync/src/announcement.rs`, design #6287 section 3). Signed by the world key, which is also the `world_id`. One schema covers two subjects: a world endpoint, or a program by content hash. `Visibility` has `Unlisted` and `Listed` only, because a private world publishes nothing.
- **Pre-join facts** (`id-caps/src/world_facts.rs`, #18843). Signed by the operator key and content-addressed by `digest_bytes()`. The record names the world, operator, ruleset, exercised capabilities and persistence policy.
- **The binding** (#18908). `Announcement::facts_hash` binds the facts record by hash. The record rides the world's own pkarr packet as a sibling `_idf` record (`world_facts_pkarr.rs`), never a registry list.
- **Registry lists** (`registry.rs`). Each list is signed by its registry key and carries each announcement verbatim. A list refuses unlisted worlds. Lists mirror under each mirror's own policy, and `retire_quietly` (#19130) gives a world a silent exit.
- **The directory view** (`registry_query.rs`, `registry_view.rs`, design #10712 v2). It shows one attributed row per world with no ranking.
- **Private worlds** are undiscoverable by every layer (`discovery_join.rs`, test `a_private_world_is_undiscoverable_by_every_layer`).

## Decision 1: a listing is a view, not a new record

A listing is the world's signed announcement plus the facts record from the same signed packet, after three checks:

1. The announcement verifies against its own key and has not expired.
2. The facts record's digest equals the bound `facts_hash`.
3. The facts record's signature verifies against the operator it names.

The listing's content address is the blake3 hash of the announcement's signed packet. A mirror or a client cites that hash to say exactly which listing it showed.

A new record type would have to carry the same fields as the announcement and the facts record, and sign them again. That gives two sources of truth for one world, and a third key that could disagree with the world key. The view keeps one signature per author: the world key for the announcement, the operator key for the facts, and the registry key for inclusion.

**App listings** are program-subject announcements, keyed by the program's content hash. Facts are world-only, so an app announcement that binds a facts hash is refused. Install remains the gallery's decision under operator policy. A listing is discovery only and never overrides that decision, just as a registry inclusion never overrides a portal grant (#1068).

## Decision 2: the private-world rule is absence

A private world publishes no announcement. It therefore has no pkarr packet, no facts record and no registry entry, and there is no field to hide. The rule holds by construction, not by filtering:

- A listing carries no membership and no world content hash. The facts record states policy, never members or state.
- A registry listing must be `Listed`. An unlisted world offered as a registry listing is refused, so a registry that lists one anyway cannot turn it into a listing. A direct lookup by key or invite may still show an unlisted world, as design #6287 section 6 allows.
- A world leaving discovery for privacy exits silently, by expiry or `Registry::retire_quietly`. A tombstone reason must never state a privacy transition (lane 1811-B-JK's rule on #18855).

A visibility field on the facts record was rejected. A field that says "private" is itself a published record that a private world exists.

## Failure is a refusal

`verify_listing` refuses the whole listing for any of these:

- the announcement fails to verify or has expired;
- an unlisted world is offered from a registry;
- a bound facts record is missing;
- the facts record does not match the bound hash, or a record is supplied that the announcement does not bind;
- the facts record's signature fails;
- an app binds facts.

The view never shows a world "without facts" because its facts failed. A world that binds no facts lists as `Unbound`, with no operator, and the client warns about that in the words `FACTS_ABSENT_DISCLOSURE` already uses.

## Slices

1. **This slice.** `id-sync/src/listing.rs` adds `Listing`, `verify_listing`, `ListingRefusal` (with stable codes) and `ListingSource`, with tests for each acceptance criterion of #18855.
2. **Next.** Render `Listing` in the registry view: a row shows the operator and verified facts, or the unbound warning, and refused rows state their code. This touches `registry_view.rs` and its CLI and endpoint surfaces.
3. **Later.** Ranking and manipulation (research gap section 5, third bullet) stay out of scope. The view keeps its fixed order by name, then by world key.
