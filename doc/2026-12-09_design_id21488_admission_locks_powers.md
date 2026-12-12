# Design: declarative admission locks and granular world powers

- **Date:** 2026-12-09
- **Status:** design record; slice 1 is specified to the level a build lane
  can start from it.
- **Issue:** [#21488](https://github.com/developing-today/code/issues/21488)
  (IDEA-0548), programme epic
  [#2056](https://github.com/developing-today/code/issues/2056), refs
  [#18437](https://github.com/developing-today/code/issues/18437).
- **Source:** `doc/2026-12-02T19-30-00Z_research_track-a-history-prior-art/README.md`
  (PennMUSH `@lock` and `@power`, lines 159-171). The spatial interest and
  zone handoff leg is out of scope here; it moved to TD-NEW-07 (IDEA-0549).
- **Builds on, does not re-decide:**
  - `doc/2026-11-08_design_id6015.md` (parcels as capability domains):
    effective authority at a point is world ceiling ∩ enclosing parcel
    policies ∩ the actor's grant chain, every layer only narrows, and
    exclusions at any enclosing level win.
  - `pkgs/id/crates/id-caps/src/world_scopes.rs` (`WorldScopes`, the
    participant scope bits and the admin-only `BUILDER` and `MODERATOR`
    bits).
  - `pkgs/id/crates/id-caps/src/role_config.rs` (`RoleDefinition`,
    `RoleRegistry`, audited role grants).
  - `pkgs/id/crates/id-caps/src/cap_expr.rs` (`CapExpr`, the bounded
    capability-requirement language of IDEA-0446 and IDEA-0534).

## Decision summary

| Question                   | Decision                                                                                                                                                                                                               |
| -------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| What a lock is             | A bounded, side-effect-free boolean expression (`LockExpr`) attached to one domain (world, parcel or room) for one admission verb. It only narrows: it can refuse what scopes allow, never allow what they do not (§2) |
| Relation to `CapExpr`      | A separate type with the same bounding discipline. `CapExpr` stays negation-free; `LockExpr` has `not`, restricted to facts the world holds (§3)                                                                       |
| Verbs                      | `enter`, `use`, `speak`, `build`, `delegate`, each paired with the scope it narrows (§2.2)                                                                                                                             |
| Predicates                 | `key`, `role`, `tag`, `member` (writer set), `scope`, `lock` (indirect delegation), `true`, `false`. No `eval` or attribute locks (§3, §6)                                                                             |
| Petnames                   | Authoring sugar only: resolved to `key` atoms when the lock is saved, so every host evaluates the same lock (§3.3)                                                                                                     |
| Composition across domains | A conjunction: world lock ∧ every enclosing parcel lock ∧ the room lock, for the same verb. A domain with no lock for a verb is unlocked for it (§4)                                                                   |
| Powers                     | A new `WorldPowers` bit set beside `WorldScopes`, issued only by the world admin, scoped to a domain, attenuated like everything else. `BUILDER` and `MODERATOR` keep working as named power presets (§5)              |
| Enforcement and audit      | The world host evaluates the lock in the same path that checks scopes, and journals every lock change and every refusal with the atom that decided it (§4.3)                                                           |

## 1. Why locks, and why not scripts

`WorldScopes` answers "what may this capability do in this world". It cannot
say "only the moderators may speak in the stage room", "anyone may enter
except people tagged `suspended`", or "you may build in this parcel if you
are in the builders set or the parcel owner's friends set". Today each of
those needs either a new scope bit or code in the world program. PennMUSH
showed a third way that held up for decades: a small, typed boolean lock per
object and per action, readable by anyone who may see it and evaluated with
no side effects. The research verdict (source line 164) asks for exactly
that, and asks that admin rights be split into granular powers rather than
one superuser bit (line 165).

## 2. The lock

### 2.1 Shape

```text
LockExpr  = AllOf [LockExpr]      -- all-of; AllOf [] is true
          | AnyOf [LockExpr]      -- any-of; AnyOf [] is false
          | Not LockExpr          -- not; only over world-held atoms (§3.2)
          | Atom Predicate
Predicate = Key <agent key>                 -- this exact agent
          | Role <role name>                -- holds this role in the world
          | Tag <tag name>                  -- the world tagged this agent
          | Member <writer-set id>          -- admitted by the set's current version
          | Scope <scope name>              -- the presented capability carries it
          | Lock <domain ref> <verb>        -- passes that domain's lock (indirect)
          | True | False
```

The authoring form is TOML, matching `CapRequirementsDoc`:

```toml
[lock.speak]
any-of = [
  { role = "moderator" },
  { all-of = [ { member = "<set id>" }, { not = { tag = "muted" } } ] },
]
```

### 2.2 Verbs

A lock is stored per domain and per verb. Each verb narrows one existing
scope; the scope check still runs first and is unchanged.

| Verb       | Narrows scope | What it gates                                                 |
| ---------- | ------------- | ------------------------------------------------------------- |
| `enter`    | `JOIN`        | joining the world, entering the parcel or room                |
| `use`      | `INPUT`       | submitting input to objects in the domain                     |
| `speak`    | `CHAT`        | sending chat lines in the domain (reading stays on `HISTORY`) |
| `build`    | `BUILDER`     | installing or upgrading program and objects in the domain     |
| `delegate` | `DELEGATE`    | minting narrower capabilities that name this domain           |

An action is admitted when its scope is present **and** the lock for its verb
passes in every domain the action touches (§4). A lock never stands in for a
missing scope, which keeps the existing rule that `BUILDER` and `MODERATOR`
are admin-issued and never implied.

### 2.3 Bounds

Locks inherit `CapExpr`'s denial-of-service discipline, sized for admission
checks that run on every join and every chat line:

- depth at most 12, nodes at most 128 per lock;
- at most 4 indirect `lock` hops along any path, counted across domains;
- evaluation is a single walk with short-circuiting, linear in nodes plus the
  nodes of referenced locks, and needs no clock, randomness, network or
  storage beyond the fact snapshot in §3.1;
- names (roles, tags) are at most 64 bytes, the same order as
  `role_config::MAX_NAME_BYTES`.

Anything over a bound is refused when the lock is saved, not when it is
evaluated, so an over-sized lock can never be in force.

## 3. Facts, negation and determinism

### 3.1 The fact snapshot

A lock is evaluated against an `AdmissionFacts` snapshot the host builds once
per check:

- the acting agent key;
- the roles the agent holds in this world (`RoleRegistry` grants);
- the tags the world has put on the agent (journaled, see §4.3);
- the writer-set memberships the lock names (current versions only);
- the effective `WorldScopes` of the presented capability chain.

### 3.2 Where `not` is allowed

`CapExpr` has no negation because a requester can widen or narrow its own
offer, and negation would let it gain by offering less. The same trap exists
here for one atom: `Scope` is a fact the subject presents, so
`not { scope = "builder" }` could be passed by presenting a narrower
capability. Every other atom is a fact the world holds (its role grants, its
tags, owner-signed set versions, the agent key itself), which the subject
cannot withhold.

Rule: **`Not` may wrap only subtrees whose atoms are `Key`, `Role`, `Tag`,
`Member`, `True` or `False`.** A `Not` over a subtree containing `Scope` or
`Lock` is refused at save time (`Lock` is refused because the referenced lock
may contain `Scope` and may change later). This keeps bans expressible, which
is the main use of negation ("everyone except tag `suspended`"), and keeps
the monotonicity guarantee for everything the subject controls.

### 3.3 Determinism

Every host that evaluates a lock must reach the same answer from the same
journal. Two consequences:

- **Petnames are resolved at save time.** A petname is local to the person
  who wrote it, so `petname = "alice"` in the authoring form is replaced by
  the `Key` it named in the author's petname book when the lock is saved. The
  stored lock carries keys only; editors show the author's petnames again on
  display. This also means renaming a petname never changes who a lock admits.
- **Unknown atoms fail closed.** An unknown role, tag or set evaluates to
  false, and an unknown predicate kind is refused at save time. A missing
  referenced lock in an indirect `Lock` atom evaluates to false, never true.

## 4. Composition and enforcement

### 4.1 Across domains

For an action in room `r` inside parcels `p1 ⊃ p2` in world `w`, the verb's
locks compose as

```text
admitted = scope_ok ∧ lock(w, verb) ∧ lock(p1, verb) ∧ lock(p2, verb) ∧ lock(r, verb)
```

with a missing lock read as `True`. This is the `#6015` nesting rule applied
to locks: every layer narrows, and a ban written at any enclosing level (a
`Not` over a tag or key in that level's lock) cannot be undone by an inner
level.

### 4.2 Indirect locks

`Lock <domain ref> <verb>` evaluates another domain's lock for a verb, the
PennMUSH `@obj` indirection. It lets a set of rooms share one "staff only"
lock kept in one place. Rules: the referenced domain must be in the same
world; cycles are refused at save time by walking references; the hop budget
in §2.3 bounds evaluation even if a later edit elsewhere would create a cycle,
and an exhausted budget evaluates to false.

### 4.3 Storage and audit

Locks are world configuration, journaled like role definitions:

- `lock.set` and `lock.clear` events carry the domain, the verb, the new
  canonical lock bytes and their hash, the actor, and the lock version
  (1 at create, +1 per edit). Refused edits are journaled too, with a stable
  refusal code, mirroring `RoleConfigEvent`.
- `tag.add` and `tag.remove` events put and take tags on agents. Tags are
  world state with no authority of their own; they matter only through locks.
- A refused admission records the verb, the domain whose lock refused, and
  the first atom on the deciding path, so "why can't I speak here" has an
  answer for anyone holding the `SEE_LOCKS` power (§5) and for the actor
  themself (who sees which domain refused, not the lock's contents).

Evaluation sits in the world core next to the scope check
(`id-worlds/src/world/core/operations.rs`, `authorize`), so every entry path
that already checks scopes checks locks with no second code path.

## 5. Granular powers

### 5.1 Why a new type

`WorldScopes` is a `u8` with seven bits in use and a fixed meaning per bit
that is journaled. Squeezing admin powers into the last bit, or widening the
type, would mix participant scopes with operator powers in one set that
`ALL` and `GUEST` presets already reason about. A separate `WorldPowers`
bit set (a `u16`) keeps the two apart and lets powers grow.

### 5.2 The powers

| Power        | Allows                                                        | Existing equivalent     |
| ------------ | ------------------------------------------------------------- | ----------------------- |
| `INSTALL`    | install and upgrade the domain's program                      | `BUILDER`               |
| `REVOKE`     | revoke a participant's capability                             | `MODERATOR`             |
| `BOOT`       | end a participant's current session without revoking          | part of `MODERATOR`     |
| `MUTE`       | add and remove the reserved `muted` tag                       | new                     |
| `TAG`        | add and remove any other tag                                  | new                     |
| `EDIT_LOCKS` | set and clear locks in the domain and below                   | new (world admin today) |
| `SEE_LOCKS`  | read lock contents and refusal traces in the domain and below | new                     |
| `ZONE`       | create, subdivide and merge parcels inside the domain         | new (#6015 authoring)   |
| `QUOTA`      | change quota classes for roles in the domain                  | new                     |

### 5.3 Rules

- **Admin-issued only.** Like `BUILDER` and `MODERATOR` today, no power is
  implied by a ceiling or handed out through `DELEGATE`. The world admin
  grants powers, normally through a role definition's new `powers` field.
- **Scoped to a domain.** A power is granted for a domain and applies there
  and in every domain nested inside it, never above it. `EDIT_LOCKS` on a
  parcel cannot touch the world lock.
- **Attenuated like everything else.** Effective powers at a point are the
  intersection along the grant chain and the enclosing domains, by the #6015
  rule.
- **Back-compatible presets.** A capability carrying `BUILDER` has `INSTALL`;
  one carrying `MODERATOR` has `REVOKE`, `BOOT` and `MUTE`. Existing journals
  and the `builder` and `moderator` role presets keep their meaning, and
  nothing that reads `is_builder()` or `is_moderator()` changes.
- **Role definitions gain `powers`.** `RoleDefinition` adds an optional
  `powers` field (default empty, so existing configuration loads unchanged)
  validated like `ceiling`: only recognized bits.

## 6. Rejected options

- **PennMUSH `eval` and attribute locks** (a lock that runs a predicate the
  builder wrote). They are the most powerful part of `@lock` and the part
  that breaks auditability: the answer depends on code, not on facts. A later
  design may allow a pure, budgeted Roc predicate as an atom; it is out of
  scope here, and nothing in this design forecloses it.
- **Carrying (`+obj`) and ownership (`$obj`) atoms.** Inventory and object
  ownership are world-program state, not host-journaled facts, so the host
  cannot evaluate them without running the program. A world program that
  wants them can set tags.
- **Reusing `CapExpr` with a negation flag.** It would weaken the one type
  whose whole safety argument is the absence of negation.
- **Locks as a replacement for scopes.** Keeping the scope check first means
  a bug or an over-permissive lock can never grant more than the capability
  allowed.

## 7. Build slices

1. **`LockExpr` core (pure, `id-caps`).** New module
   `id-caps/src/admission_lock.rs`: the types in §2.1, TOML and canonical
   JSON parse, `validate` (bounds, `not` placement, unknown predicates,
   indirect cycles over a supplied resolver), `evaluate(lock, verb, facts,
resolver) -> Decision { admitted, deciding: Option<AtomPath> }`, and unit
   tests for every rule in §2.3, §3 and §4.2. No world wiring.
2. **`WorldPowers` (pure, `id-caps`).** The type and table in §5.2, the
   `BUILDER`/`MODERATOR` presets, `RoleDefinition.powers` with validation,
   and serde round-trip tests proving old role configuration still loads.
3. **World wiring (`id-worlds`).** Journaled `lock.*` and `tag.*` events,
   petname resolution at save, composition across world, parcel and room in
   `authorize`, refusal traces, and the `EDIT_LOCKS`, `SEE_LOCKS`, `TAG` and
   `MUTE` checks.
4. **Surfaces (`id-cli`, `id-web`).** `id world lock set|show|clear|test`
   (with `test` printing the decision and deciding atom for a named agent),
   `id world tag add|remove`, and the web equivalents.

Slices 1 and 2 are independent and can land in either order; slice 3 needs
both; slice 4 needs 3.

## 8. Open points

- Whether `speak` should also gate reading in a room with a `HISTORY`-only
  audience. Default here: no, reading stays on `HISTORY`; a later verb can be
  added without changing any stored lock.
- Room identity before #6015's parcel records land in code. Default: a room
  is a parcel whose extent is one room id, so slice 3 needs no separate room
  type.

## 2026-12-09T21:15Z Progress: slice 3a (world domain)

Slice 3 is split. Slice 3a wires the `world` domain into `id-worlds`:

- Journal version 29 adds `lock_set`, `lock_cleared`, `tag_added` and
  `tag_removed`. Replay checks each lock's shape and that versions only
  grow; checkpoints re-emit the standing locks and tags.
- `authorize` asks the world lock of every verb whose scope the request
  needs, after the scope check and expiry, so a lock only narrows. A
  refusal names the verb and the domain, never the lock.
- Facts: the capability's account key and other keys, the directory
  `moderator` role, the world's tags on the account, and the chain's
  effective scopes. Writer-set `member` atoms fail closed for now, and a
  lock may not name the all-zero key that guests carry.
- Powers: the process admin holds all; a directory moderator holds the
  `MODERATOR` preset (`REVOKE`, `BOOT`, `MUTE`). Lock edits need
  `EDIT_LOCKS`, reading locks `SEE_LOCKS`, the `muted` tag `MUTE` and any
  other tag `TAG`.
- Petname resolution at save is a surface concern and moves to slice 4.

Slice 3b adds parcel and room domains once #6015's parcel records exist,
plus refused-admission audit traces for `SEE_LOCKS` holders.

## 2026-12-09T22:40Z Progress: slice 4a (wire and CLI)

PR #21646 adds the wire and command-line surface for world locks and tags.

- Five opening admin frames: `set_world_lock`, `clear_world_lock`, `get_world_locks`, `add_tag` and `remove_tag`. Each takes the admin token, or a signed request that the actor judges by world powers. The signed targets are `PUT`/`DELETE /world/<w>/locks/<verb>` (the PUT body is the lock as compact JSON), `GET /world/<w>/locks`, and `PUT`/`DELETE /world/<w>/tags/<subject>/<tag>`.
- Four replies: `world_lock`, `world_lock_cleared`, `world_locks` and `tag`.
- Shell contract revision 24.
- `id world lock <node> set|show|clear` and `id world tag <node> add|remove`.

Still open:

- `lock test` (dry-run a lock against an account).
- Petname resolution for tag subjects.
- The web surface.
- Slice 3b: the parcel and room domains (waits on #6015) and refused-admission audit traces.

## 2026-12-09T23:30Z Progress: slice 4b (lock dry run)

- `WorldCore::account_facts` builds the fact snapshot for an account by id; `admission_facts` now delegates to it, so a live check and a dry run read the same facts.
- `WorldCore::test_admission_lock` asks one verb's lock alone (no scope check first) and returns `locked`, `admitted` and the deciding atom. Behind the `SEE_LOCKS` power; an unknown account is refused.
- Wire: `test_world_lock` (signed `GET /world/<w>/locks/<verb>/test/<subject>`, body the scope names as compact JSON or empty), answered by `world_lock_test`. Shell contract revision 25.
- CLI: `id world lock <NODE> test <VERB> --subject <ACCOUNT> [--scope <SCOPE>]...`.
- Still open: petname resolution for subjects, the web surface, slice 3b (waits on #6015).

## 2026-12-09T23:55Z Progress: slice 4c (petnames at save)

Petname resolution lands in `id-cli`, as §3.3 says it should, since a
petname book is local to its owner:

- `id world lock set` reads `{ petname = "…" }` atoms in the lock document
  and replaces each with the `{ key = "…" }` it names in the owner's book
  (`--petnames <journal> --owner <key>`) before the document is checked or
  sent. The host never sees a petname.
- `id world lock test --subject` and `id world tag <SUBJECT>` take a
  petname too when a book is given; a 64-hex key passes through.
- A document that uses petnames without a book, a petname the owner lacks,
  or one that names a non-key account fails before connecting.

Still open: the web surface, and slice 3b (parcel and room domains, waits
on #6015).

## 2026-12-10T15:00Z Progress: slice 4d (web routes)

- `id-web` serves the lock and tag frames over HTTP: `GET /api/world/{w}/locks`, `PUT`/`DELETE /api/world/{w}/locks/{verb}`, `GET /api/world/{w}/locks/{verb}/test/{subject}` and `PUT`/`DELETE /api/world/{w}/tags/{subject}/{tag}`.
- Each route builds the session frame and hands it to the new `id_worlds::world_session::admission_http`, so authority, power checks and audit records are the session's own. The answer is the session's server frame as JSON.
- Credentials: the world admin secret in either spelling, or a signed request in the `x-id-*` headers. The signature covers the frame's canonical target (`/world/<w>/...`), not the route path, so one signed request works on both carriers.
- An unsigned, non-admin request is now a typed `Unauthenticated` refusal (401 on HTTP); the message is still "admin denied".
- The routes never create a world. `contract/world-openapi.v1.json` and its drift test list the new paths.

Still open: slice 3b (parcel and room domains, waits on #6015), and an explorer page over these routes if one is wanted.
