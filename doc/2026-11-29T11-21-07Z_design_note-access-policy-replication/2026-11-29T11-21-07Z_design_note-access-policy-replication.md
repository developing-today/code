# Design: note access policies replicate with the note log (#16717)

Status: design record for issue #16717 (split out of #3819 by its
2026-11-24 triage, task 22437). No implementation in this record; the
implementation follow-on it spawns is named in §6. Written 2026-11-29
by lane 0507-E from a firsthand read of the code on main:
`pkgs/id/crates/id-store/src/note_checkpoints.rs` (1244 lines) and
`pkgs/id/crates/id-store/src/notes.rs` (779 lines).

## 1. The gap, restated from the code

`NoteCheckpoints` (note_checkpoints.rs) folds a note's history from
signed events alone: `NoteOp::Create` (kind `note.create`) and
`NoteOp::Revise` (kind `note.revise`), folded order-independently by
`fold_notes`. Access policy is the one thing the events do not carry.
A note's policy lives only in the in-memory
`policies: HashMap<Hash, NotePolicy>` map, set by
`create_with_access` or by `set_access` (which requires the caller to
hold `NoteRole::Admin` — the owner, who is the create event's author,
or an admin grant; #2048 Q2). The host persists the map beside the
events as `NotePolicyRecord` snapshots (`.note-checkpoints.json`) and
re-states it after a rebuild with `seed_policies`; `seed_policies` is
a trusted restore (no author, no admin check) that refuses a record
naming an unknown note or an owner other than the create author.

Consequence, in the module's own words: "a policy that is never
re-stated is a policy silently reopened to public." A peer that
receives only the events — the normal replica-sync case — enforces
**no** policy on a scoped note until the owner's snapshot reaches it
by some other path. The write boundary (appends by write grant,
attributed) is therefore only as strong as the local snapshot's
distribution.

## 2. Decision 1 — carrier: signed policy events in the note log

**Chosen: policies travel as signed events in the note log itself** —
a third note kind, `note.set_access`, carrying a new
`NoteOp::SetAccess` variant, folded by the same fold that folds
revisions.

Rejected alternatives:

- **A separate signed policy log synced alongside.** Two streams must
  be kept in causal sync forever, and a peer can hold either one
  without the other — which is exactly the failure being fixed, moved
  one layer down. It also doubles the sync, persistence and
  rebuild surface for one note's state.
- **Riding the selective-sharing grants replication (#5800).** A
  different model: #5800's grants are node-local sharing decisions
  (what this node shows a peer), not note access policies (what any
  holder of the note may do). Conflating them couples a note's policy
  to whichever node shared it, and a note received by a path other
  than selective sharing would still arrive policy-less. The issue
  itself names this conflation as the thing not to do.

Why the note log wins: the log is already the unit of replication and
rebuild (`from_events`), its fold is already order-independent, and
its events are already signed and attributed. A policy event inherits
all of that for free, and "the events are the durable state" becomes
true of the whole note, policy included.

## 3. Decision 2 — authority and fold rules for `note.set_access`

Event shape (the implementation follow-on pins the encoding):

- Kind: `note.set_access`.
- Op: `NoteOp::SetAccess { note: Hash, access: NoteAccess, parents: Vec<Hash> }`
  where `note` is the note's stable ID (its `note.create` event ID),
  `access` is the full replacement policy (the same `NoteAccess`
  value `set_access` takes today — replace, not patch), and `parents`
  names the policy events this one supersedes: empty for a note's
  first policy event (which then builds on the create event), else
  the current policy head(s) — the same causal-parent discipline
  `Revise` applies to revisions, applied to the policy chain.
- The event's author is its signer, as for every note event.

Authority — checked twice, at the two points the codebase already
distinguishes:

- **Append time** (unchanged behaviour): `set_access` keeps its
  current check — the caller must hold Admin on the note under the
  current local policy — and now additionally appends the signed
  `note.set_access` event instead of only mutating the local map.
  `create_with_access` appends the create event and then the note's
  first `note.set_access` event (parents empty), signed by the
  creator.
- **Fold time** (new): a `note.set_access` event is valid only if its
  author held Admin under the policy state produced by its named
  parents — the owner always qualifies; anyone else needs an Admin
  grant in the parent policy state. An event that fails this check
  fails the fold, the way a revision naming an unknown parent fails
  it today: policy state is security state, and a fold that silently
  skipped a forged policy event would also silently skip a genuine
  one delivered in the same batch. (The rejected softer rule —
  ignore unauthorised policy events and fold the rest — is named
  here so the choice is deliberate: it makes "my tightening was
  dropped by the fold" indistinguishable from "it never arrived".)

Conflict resolution — concurrent policy heads. Two authorised admins
can set policy concurrently from the same parent, producing two
policy heads, exactly as concurrent checkpoints produce two revision
heads. The fold never picks a winner silently:

- The note's **policy heads** are the `note.set_access` events no
  other policy event names as a parent. One head: that event's access
  is the policy.
- More than one head: the effective policy is the **restrictive
  merge** of the heads — `Public` only if every head is `Public`;
  otherwise `Scoped` with, per principal, the *minimum* role granted
  by any head (a principal granted by only some heads is granted at
  the minimum of the heads that grant it, and a principal no head
  grants is ungranted). Restrictive merge means a concurrent
  *loosening* never takes effect until it is the sole head, while a
  concurrent *tightening* is never lost. This mirrors the note
  layer's existing stance that joining revision heads is explicit:
  a later `note.set_access` naming **all** current heads as parents
  supersedes them and restores a single head with exactly its stated
  policy.
- The fold is order-independent: heads are a property of the event
  graph, and the restrictive merge is commutative and associative,
  so every peer folding the same event set computes the same
  effective policy.

## 4. Decision 3 — fail mode while a policy is unknown

**Fail closed wherever closed is knowable; the public default remains
only where "no policy" is a fact, not an absence of evidence.**

- After this design, "the note has a policy" is a fact *of the log*:
  a note whose log contains any `note.set_access` event is governed
  by §3, on every peer, from the fold alone. The rebuild default of
  `from_events` (every note public) survives only for notes whose
  logs contain no policy event at all.
- For a plain `create()` note, no policy event is the truthful state
  — the Q3 default (public) is the recorded intent, not a gap — so
  nothing changes for public notes' availability.
- The one residual window is **partial** replication: a peer that has
  received a scoped note's revisions but not yet its policy event
  cannot distinguish that note from a public one. This design closes
  it by a delivery rule on the sync layer, not by a fold default:
  **for any note, its `note.set_access` events are delivered before
  or with its revisions** (they are few, small, and causally prior —
  the first policy event builds on the create). A peer that holds a
  create event known to come from `create_with_access`… cannot know
  that from the create alone, so the rule is unconditional: policy
  events lead. Under full-log sync (today's `from_events` path) no
  window exists at all.
- Rejected: making an *unreplicated* policy fail closed by treating
  every note as scoped until proven public. That inverts the Q3
  default Drew's design settled (notes are public by default), breaks
  every genuinely public note on every fresh peer, and still cannot
  distinguish "scoped, policy in flight" from "public" — it pays the
  availability cost without buying the information.

## 5. Decision 4 — migration: snapshots keep working, events win

- `seed_policies` stays, with its current refusals (unknown note,
  wrong owner), as the trusted restore path for pre-migration hosts.
- **Precedence: folded policy events beat seeded records.** If the
  log holds any `note.set_access` event for a note, a seeded record
  for that note that disagrees with the folded effective policy is
  refused (a new refusal alongside the two existing ones), naming the
  conflict — the two sources must never disagree silently, and the
  signed, replicated source is the one that can be checked.
- If the log holds no policy event for a note, a seeded record
  applies exactly as today and acts as the base state: the first
  `note.set_access` event appended afterward takes its authority
  from that seeded policy (the seeder's Admin holders are the ones
  who may sign it).
- Host migration is lazy and per-note: at the first policy touch
  after upgrade — or in a one-time pass an implementation may add —
  the host appends, for each note with a recorded policy, a first
  `note.set_access` event restating it, signed by the owner (the
  owner always holds Admin, so no grant archaeology is needed).
  Until a note is migrated, its snapshot path works unchanged;
  `.note-checkpoints.json` files in the wild keep working throughout.
- `policies()` keeps returning only *recorded* policies, so the
  #5678 fall-through (user default, then server default, before
  public) stays observable for notes with genuinely no policy.

## 6. What this spawns

One implementation follow-on (filed with this record): add
`note.set_access` / `NoteOp::SetAccess` to id-store — fold rules per
§3, `set_access` / `create_with_access` appending events, `seed_policies`
precedence per §5, and tests pinning: a rebuilt-from-events log
enforces a scoped policy with no seeding; a forged policy event fails
the fold; concurrent heads fold to the restrictive merge; an explicit
join restores a single head; a disagreeing seed is refused.

#3819's first acceptance criterion ("recovers its latest known
revision and history across server restart/replica sync") is annotated
on #3819 to point at #16717 and that follow-on: revision history
already meets it; policy recovery across replica sync is the part
this design covers.
