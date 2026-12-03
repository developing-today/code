# The priority model: importance, urgency, and effective pressure

This is the agent-facing statement of how priority works across the
fleet: what the words mean, who sets what, and how the GitHub labels,
the queue's stored values, and the dependency graph fit together. It
exists so no agent has to re-derive the model from fragments.

Sources it consolidates (the ratified record; this file interprets
nothing against them):

- The `priority/*` label definitions on GitHub (2026-10-25 label
  taxonomy: `priority/` is exactly critical / high / normal / low;
  `effort/` is the sizing system). The taxonomy itself is canonically
  homed at [label-taxonomy.md](label-taxonomy.md) (#16865), which also
  records the live drift from that four-band statement.
- #7030 — Drew's ratification of the stored queue bands
  `expedite = 15` and `next-up = 25` (comments 6715673367 and
  6786217364), and the protected owner priority policy.
- #19177 — Drew's 2026-12-03 ruling replacing the trailing-zero
  scale with the dense 1–9 scale; the bands' equivalents on the
  new scale are `expedite = 1` and `next-up = 2`. This ruling
  supersedes the numeric half of the #14100 named-scale amendment
  and is the one deliberate renumbering of stored values: the
  v1 → v2 translation is the explicit profile mapping in
  `work/priority.rs` (`queue_v1_to_v2_mapping`).
- #9199 / #9200 — the distributed priority design
  (`doc/2026-11-13T03-20-24Z_design_pm-stack-fleet-orchestration/`),
  whose contract the queue profile implements.

Where this file and the design record disagree, the design record
wins for the contract and this file gets fixed. Where code disagrees
with either, that is a bug — several are filed and linked below.

## Priority is not one number

Three questions are kept separate. Conflating them is the defect
this model exists to prevent.

1. **Importance** — how much it matters: the expected impact or
   value if the work is done, and the harm if it is not. Set by
   Drew, or by an agent recording evidence on the issue. Importance
   is **never derived from urgency**. In the queue contract
   (PRI-02, #9479) it is a nullable, non-numeric assessment — a
   level label plus source and evidence references. Null means
   _unassessed_, never zero.
2. **Urgency** — how soon it must move. This is the one axis the
   queue stores: the task's integer `priority` **is** intrinsic
   urgency (lower = sooner) under the versioned profile below.
   On GitHub, the four bands are the human projection of urgency
   with importance folded in at the top: critical's definition is
   harm-based, and high is explicitly "important _and_
   time-sensitive".
3. **Effective pressure** — what the situation does to an item
   _right now_: its intrinsic urgency adjusted by hard-dependency
   position, verified deadlines, and temporary opportunity boosts.
   Pressure is **derived, never stored as truth and never written
   back over intrinsic urgency**. Every derived value must be
   explainable: which factors, from which sources, at which graph
   revision.

Lifecycle facts are not axes: workflow state, ownership, leases,
and one-shot directives (`do_now`, direct session) are separate
things. `expedite = 1` is a stored band, never a directive.

## The bands (GitHub) and the profile (queue)

GitHub labels are the coarse, human-facing contract — exactly one
band per issue:

| Label               | Definition (the label's own description)                          |
| ------------------- | ----------------------------------------------------------------- |
| `priority/critical` | Drop everything: main broken, security exposure, repo-wide outage |
| `priority/high`     | Important and time-sensitive                                      |
| `priority/normal`   | Ordinary priority (the default)                                   |
| `priority/low`      | Nice to have; do when convenient                                  |

The queue's stored urgency is finer — profile **`fleet.queue` v2**
(`pkgs/fleet/crates/fleet-queue/src/work/priority.rs`), the dense
1–9 scale of #19177, lower = sooner. Every integer in range is a
step, so no in-range value can be off-profile or quarantined;
out-of-range values are rejected at enqueue with a clear error.
Bands map to the profile **by name, never by arithmetic**; stored
values are exact and are never snapped to a neighbour:

| Profile value | Name                            | GitHub projection   |
| ------------- | ------------------------------- | ------------------- |
| 1             | immediate (expedite band, #7030)| `expedite`          |
| 2             | now (next-up band, #7030)       | `next-up`           |
| 3             | critical                        | `priority/high`     |
| 4             | urgent — the profile default    | `priority/normal`   |
| 5             | very-high                       | `priority/normal`   |
| 6             | high                            | `priority/low`      |
| 7             | medium                          | `priority/low`      |
| 8             | low                             | `priority/low`      |
| 9             | minimal                         | `priority/low`      |

The GitHub category of a value is derived by range (≤1 critical ·
2–3 high · 4–5 normal · ≥6 low — the divide-by-10 carry of the v1
ranges, so every migrated value keeps its category); the table's
projection column names the *band* label where one exists. On the
dense scale the expedite band coincides with the top step: a
reprioritize to 1 projects the `expedite` label. (Profile v1 —
10 critical, 15 expedite, 20 high, 25 next-up, 30, 40 normal,
50, 70 low, 90 — is retained as a historical profile; v1 values
reach v2 only through the explicit mapping.)

Rules that follow:

- **Label → value** happens at enqueue (a payload labelled
  `expedite` stores 1, else `next-up` stores 2, overriding the
  packet's stated value) and through named dispatch inputs.
- **Removing the last priority label does not change a stored
  queue value.** It raises a triage need on the item
  (`label_removed_needs_triage`), nothing more.
- **Legacy bands are not bands.** `priority/medium` and
  `priority/very-high` exist in this repo only as leftovers.
  Re-judge per issue, with a reason comment: medium → normal by
  default; very-high → high unless the issue meets critical's
  definition. Never file a new issue with a legacy band.
- The singleton labels `expedite`, `now`, `next`, `next-up` are
  intake vocabulary. `now` / `next` are Org Project gates, not
  bands; only `expedite` / `next-up` also name profile bands.
- `effort/` (xs <30m, s <2h, m <1d, l multi-day) is **sizing,
  never a priority axis**. It breaks ties within a band (smaller
  first) and discounts pressure inheritance (below); it never
  changes a band by itself.

## Pressure: how a blocker inherits

Only true **hard** dependency edges (blocker → dependent) gate
eligibility or transmit pressure. Parent/child hierarchy, advisory,
related, and duplicate edges transmit nothing.

- A hard blocker's effective urgency may rise toward its most
  urgent dependent's effective urgency — inheritance can _match_
  pressure, discounted by the blocker's effort and the dependent's
  actionability: a multi-day, speculative blocker inherits a
  bounded pull, not the dependent's band. (Derivation shape:
  `effective(B) = min(intrinsic(B), min over dependents D of
(effective(D) + discount(B, D)))`, discount ≥ 0 growing with B's
  effort and falling with D's actionability.)
- **Cap: inheritance alone never produces critical (3) or
  expedite (1).** Those values require their own evidence (main
  broken, security exposure, repo-wide outage) or Drew's protected
  ruling. Pressure cannot manufacture critical out of a graph.
- A blocked issue keeps its intrinsic band. Being blocked changes
  effective pressure — its own and its blockers' — not its label.
- **Age alone never escalates anything.** Aging is bidirectional
  and evidence-based (deadlines, pivots, freshness, effort, value);
  at most one ordinary automated move per item per sweep; every
  move records reason, evidence, and previous/new values.
- Opportunity boosts are separate temporary factors (at most two
  profile steps in the landed contract) with a start and an
  expiry; expiry triggers retriage, not silent burial.

## Who sets what

- **Bands** — any agent, at filing and at triage. Standing duty:
  every open issue carries exactly one band, and the band must be
  _correct_ against the definitions above, not merely present.
  A band Drew set personally is final: flag a suspected error,
  never override it.
- **Queue values** — producers at enqueue (packet-stated values
  must be on the profile) or via the label-band override;
  reprioritize within the profile.
- **The protected expedite set** — Drew only. Its membership,
  value, and peer placement cannot be changed by routine manual
  writes, aging, clump moves, label normalisation, or a hysteresis
  bypass (`OWNER_POLICY_PROTECTED`).
- **Pressure** — nobody sets it. It is derived, or, until the
  derivation lands (status below), applied as judgement with the
  reason recorded on the issue.
- **"Highest-priority eligible item"** (the claim rule in
  `one-queue-claiming-work.md`) means: among items that pass the
  eligibility gates, the lowest stored urgency first — gates
  first, always; urgency never overrides a hard blocker, a hold,
  or an active lease.

## Other things named "priority" (not this model)

- **Needs-user answering priority** — a user-set integer 1–5 on
  pm-stack question rows (`push_item_stages`), sorted ascending
  with `blocked_by_count` descending as the secondary key. A local
  pm-stack axis for ordering Drew's answer queue; the
  `blocked_by_count` term is the only running analogue of pressure
  inheritance. It is not the queue scale and does not convert.
- **Board / Project strings** — `urgent / high / normal / medium /
low` on board items are display data from the Project, not the
  label taxonomy.
- **Shortlist / ladder ranks** — the `fleet agent next` intake
  ordering over labels (expedite 0, critical 1, now 2, high 3,
  very-high 3 as high, next-up 4, next 5, normal 6, medium 6 as
  normal, low 7, unranked 8; ties by lowest issue number) is an
  intake mechanism, not an axis.
- **Code Book tiers** — the programme-level merged list's seven
  tiers are a dependency argument, explicitly not a ranking of
  importance.
- **Placement `selection_priority`** orders hosts/surfaces for
  dispatch, not work.
- **Historical scales** — the charter profile (450 = High,
  1000 = ordinary default, the `d = 200` weighted formula on a
  0–2000 range) and the 2026-11-23 reprioritization-audit scale
  (code#14100) are _named historical profiles_. Interpret their
  values by named intent only; never transplant their numbers
  onto the live profile, and never compare values across profiles
  numerically.

## Growing finer granularity later

The profile is versioned so granularity can grow without breaking
the contract:

- A `fleet.queue` v2 may add named steps (for example splitting
  the 30 / 50 ranges). Existing stored values are **never
  renumbered**; translation between profiles happens only through
  an explicit, dated, named-intent profile mapping.
- Within one urgency value, ordering is the exact-integer peer
  rank (PRI-03, #9511) — rank orders peers, it never jumps across
  urgency values.
- Importance gains granularity by ratifying a level vocabulary
  for the non-numeric assessment _before_ any numeric weight is
  chosen (PRI-08 research in the landed contract).
- The four GitHub bands stay the stable human contract
  throughout; if a v2 lands, bands re-anchor to its values by name.

## Implementation status (snapshot 2026-11-29)

Honest state, so nobody has to discover it:

- **Live today:** one stored integer per queue task; claim order
  `(priority IS NULL), priority ASC, created_at ASC`; the label-band
  override at enqueue (1/2 since #19177; 15/25 on v1); the dispatch
  name table (critical 1, high 2, normal 4, low 7 since #19177).
- **Landed as a pure contract, not yet wired into the broker:**
  the `fleet.queue` v1 profile, the V2 candidate comparator, the
  protected-write gate, aging / boost / hysteresis evaluation, and
  priority explanations (`work/priority.rs`; PRI-01 #9478, PRI-02
  #9479, PRI-05 #9481–#9484). The fairness model
  (`work/selection.rs`) is likewise pure and unwired.
- **Not implemented:** dependency pressure (PRI-04, #9480 — no
  `work/relations.rs` exists); peer rank in the live claim
  (PRI-03, #9511); the shadow comparator report (PRI-07, #9485).
  Until PRI-04 lands, pressure is agent judgement recorded on the
  issue, per the rule above.
- **Known defects filed from the 2026-11-29 survey:** reprioritize
  cannot set 15/25 and its label write-back erases expedite /
  next-up (#16857 — closed by the v2 scale, on which the bands are
  ordinary settable steps); the PM console files expedite at 10 and next
  at 30 (#16858); off-scale input has three different contracts
  at three boundaries (#16859); the aggregator fabricates a
  priority of 0 for untriaged tasks and its Today ranks drop
  critical (#16860); the `agent next` priority rung cannot draw
  `priority/low` (#16863).
