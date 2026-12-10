# Design: per-session private namespace mount tables (#21473)

## Request

Issue #21473 (IDEA-0543, from the track-A prior-art research in
`doc/2026-12-02T19-30-00Z_research_track-a-history-prior-art/README.md`
§5.4 and §5.5) asks that every world or app session start from an empty
private namespace, in the sense of Plan 9's `rfork(RFCNAMEG)`, and mount
only the typed capability and storage ports that its declared requirement
expression earns. The issue names the mount points it expects:
`/store/journal/*`, `/store/blobs`, `/store/scratch`,
`/store/files/{user,world,world-user}`, `/net/http/<allowlist>`, and
`MBEFORE`/`MAFTER` union overlays for validated user asset patches.

The aim is one mechanism for two requirements that the research tracks
stated separately:

- **Track D, capability composition.** A world that wants "terminal plus a
  scoped HTTP fetch plus per-world-user files" gets exactly that set, built
  automatically from its declaration, and nothing else.
- **Track B, storage abstraction.** An app names storage needs, never
  locations. The operator decides where each need lives, so the same app
  runs on a laptop and on a multi-tenant hub without code changes.

## What exists today

Read on main at 2026-12-09T21:45Z (`7908059edc`).

- **Requirement expressions.** `id_caps::cap_expr` holds the bounded,
  monotonic `CapExpr` language (`AllOf`, `AnyOf`, `Prefer`, `Atom`, plus
  optional clauses). `evaluate_requirements` returns
  `EvalOutcome::Satisfied { granted, optional_status, agreement_digest }`,
  where `granted` maps each capability name to a `NarrowedCapGrant` whose
  parameters are already narrowed against the host ceiling and the client
  offer. There is no negation, so widening a ceiling never breaks a
  satisfied expression.
- **Storage needs.** `id_caps::storage_needs` parses `[storage.needs]`
  (`id.storage-needs/v1`, first slice of #21498). A need has a kind
  (`durable_journal`, `blob_quota`, `kv_scoped`,
  `ephemeral_session_scratch`) and a scope (`world_run`, `user`, `session`,
  `composite` for journals; `world` or `user` for shared needs). A need that
  carries a location field such as `path`, `backend` or `bucket` is refused.
  The module says plainly that binding needs to stores is a later slice.
- **Provider catalogue.** `id_caps::world_caps::PROVIDER_REGISTRY` lists 43
  providers by name (`kv.get`, `blob.put`, `http.fetch`, `fs.sandbox.read`,
  `fs.sandbox.write`, `embed.slot` and so on), each with an argument schema,
  bounds, a required participant scope, a default-ceiling flag, a side
  (`Host` or `Client`) and a disclosure class.
- **Dispatch.** `id_worlds::world::actor::execution` resolves a guest
  request by matching on the capability name (`"kv.get" =>
self.execute_kv_get(..)` and so on). Authority is checked per call: the
  registry lookup, the acting participant's `effective_scopes`, the world's
  ceiling ledger (`self.core.ledger.allowed()`) and its grant ledger
  (`self.core.ledger.is_granted`). The stores behind the calls are fixed:
  `kv.*` reads and writes `self.core.kv`, one map per world, journaled;
  `http.fetch` reads its host allowlist from
  `self.core.limits.http_fetch_hosts`.
- **Filesystem providers.** `fs.sandbox.read` and `fs.sandbox.write` are
  registered with `DefaultCeiling::Excluded` and no executor, and the actor
  test `STAGED_NO_EXECUTOR` asserts they fail closed with
  `CapError::unknown()`. `cap_agreement` already ranks the `fs.scoped`
  scope parameter (`per-world-user` narrowest, then `per-world`, then
  `per-user`) and flags `fs_plus_http_fetch` as a compound escalation.
- **World directory.** `id_worlds::world_storage` documents a flat layout:
  `<dir>/journal.jsonl` and `<dir>/modules/<blake3>.wasm`.
- **Record-store profiles.** `id_store::port_adapter` declares the
  transaction, durability and ambiguity semantics of the redb and Turso
  backends against `id_core::port`, so a binding layer has honest backend
  descriptions to choose from.
- **Composer.** `doc/2026-11-24T02-45-34Z_design_roc-platform-composer`
  §3.1 and §3.4: a composed Roc platform exposes exactly the union of the
  selected caps' surfaces, and an app is bound to its platform when the app
  compiles. Composition happens before the app builds, never at run time.

So today the shape is a single global name space of effects with
per-call permission checks, and every effect has one hard-wired backing
store. That is the shape the Plan 9 papers argue against: authority is
"can you name it and does the ACL let you", where Plan 9's is "is it in
your namespace at all".

## Decision summary

1. A **mount table** is a host-side routing table built once when a
   session opens. It maps mount paths to typed port bindings. It is never a
   filesystem the guest walks, and there is no 9P wire protocol and no
   string `ctl` files (the research's own "avoid" list).
2. The table starts **empty**. Each entry exists only because a granted
   capability or a bound storage need put it there. An effect whose
   resolution finds no mount fails closed exactly as an unknown capability
   does today.
3. The guest's **effect surface is still fixed at compile time** by the
   composed platform. The table cannot add an effect the platform lacks; it
   decides which subset of that surface is live in this session and which
   backend and partition each live effect reaches.
4. The table is **derived, not stored**. It is a pure function of the
   agreement, the parsed storage needs, the operator's binding config and
   the session identity. Its digest is recorded beside the agreement digest
   for audit and pre-flight disclosure.
5. **Scopes are partition keys**, not path prefixes the app can see:
   `user`, `world`, `world-user` and `session` become a key the binding
   prepends inside the backend.
6. **Unions are read-only lookups with one write layer**, mirroring Plan 9's
   `MCREATE`. App defaults are content-addressed and read-only; a user
   overlay goes before them only after validation.
7. **Embedded children start empty** (`RFCNAMEG`); an `Integrate` group
   shares one table (`RFNAMEG`), matching `CompositionMode` and the
   compound-part design in #21484.

## 1. The mount table

```text
MountTable {
  version: 1,
  session: SessionKey { world_id, user_id, session_id },
  epoch: u64,                      // bumped on every unmount or rebind
  mounts: BTreeMap<MountPath, Mount>,
}

Mount {
  port: PortKind,                  // Journal | Blob | Kv | Scratch | Files | HttpFetch | Surface | Assets
  providers: BTreeSet<CapName>,    // catalogue names this mount serves, e.g. kv.get, kv.set
  binding: Binding,                // operator-chosen backend, opaque to the guest
  partition: PartitionKey,         // derived from the scope and SessionKey
  limits: NarrowedParams,          // from NarrowedCapGrant / StorageNeed bounds
  union: Option<UnionSpec>,        // only for Assets
}
```

`MountPath` is a short, validated, slash-separated name. It exists for
three readers: the operator's binding config, the pre-flight disclosure,
and audit logs. The guest never passes a path to reach a mount. It calls a
catalogue effect such as `kv.get`, and the host resolves that call through
the table using the effect name and, for named needs, the need name.

### 1.1 Mount paths

| Mount path                | Port      | Mounted when                                                          | Serves                                |
| ------------------------- | --------- | --------------------------------------------------------------------- | ------------------------------------- |
| `/store/journal/<need>`   | Journal   | a `durable_journal` need named `<need>` is bound                      | journal append and read               |
| `/store/blobs/<need>`     | Blob      | a `blob_quota` need is bound, or `blob.*` is granted (need `default`) | `blob.put`, `blob.get`, `blob.delete` |
| `/store/kv/<need>`        | Kv        | a `kv_scoped` need is bound, or `kv.*` is granted (need `default`)    | `kv.get`, `kv.set`, `kv.delete`       |
| `/store/scratch/<need>`   | Scratch   | an `ephemeral_session_scratch` need is bound                          | scratch read and write                |
| `/store/files/<scope>`    | Files     | `fs.scoped` (or `fs.sandbox.*`) is granted with that scope            | `fs.sandbox.read`, `fs.sandbox.write` |
| `/net/http/<host[:port]>` | HttpFetch | `http.fetch` is granted and `<host>` survives narrowing               | `http.fetch` to that host only        |
| `/surface/<slot>`         | Surface   | the session is presented (always one; more under `embed.slot`)        | presentation                          |
| `/assets/<name>`          | Assets    | the app declares an asset set                                         | read-only asset lookup                |
| `/host/path/<declared>`   | Files     | an explicit `fs.host.explicit` specialization is granted (#21498)     | the declared host path only           |

`<scope>` is one of `user`, `world`, `world-user`. The issue's list uses
those three names; `cap_agreement` already ranks `per-world-user` as the
narrowest and `per-user` as the widest, and the table keeps that order.

Today's per-world `kv.*` and `blob.*` behaviour is the `default` need under
`world` scope. That is how slice 2 keeps existing worlds unchanged.

### 1.2 Resolution

A guest request `{ cap, args }` resolves in four steps, each fail-closed:

1. `cap` is in the registry (as today).
2. The table has a mount whose `providers` contains `cap`. For an
   effect that addresses a named need (`args.need`, default `default`), the
   mount is the one at that need's path. For `http.fetch`, it is the mount at
   `/net/http/<host>` for the URL's host, so the allowlist is the set of
   mounted hosts and `limits.http_fetch_hosts` becomes a derived value.
3. The acting participant's `effective_scopes` still allow `cap` (as today;
   the table narrows what a session can reach, participant scopes narrow
   who in the session may reach it).
4. The request's arguments fit the mount's `limits`.

A miss at step 2 returns `CapError::unknown()`, the same code an
unregistered name returns, so a guest cannot probe for what it was denied.

### 1.3 Why not a real filesystem

Plan 9's lesson is the topology (private, composable, empty by default),
not the transport. The research records two costs of copying the
transport: untyped `ctl` strings lose the static checking `id-caps` already
has, and 9P's per-walk round trips are poor over WAN links. ID keeps typed
ports and batched calls and borrows only the mount algebra.

## 2. Construction

```text
build(agreement, needs, operator_bindings, session, parent) -> Result<MountTable, Shortfall>
```

1. Start from an empty table, or for an `Integrate` member, from the group's
   table (§5).
2. For each `(cap, grant)` in `agreement.granted`, add or extend the mount
   that serves `cap`, with `limits` from the grant's narrowed parameters.
   An `http.fetch` grant adds one mount per allowed host.
3. For each need in `needs`, look up the operator binding for its kind and
   scope. A required need with no binding is a shortfall reported before the
   session opens (the pre-flight report #21498 names as a later slice). An
   optional need with no binding is left unmounted and recorded.
4. Derive each mount's `partition` from its scope and `session`.
5. Compute `table_digest = sha256("id.mount-table.v1" || canonical
encoding)`. The encoding includes mount paths, ports, providers,
   partition kinds and limits, and leaves out backend secrets and concrete
   locations, so two operators with the same shape of config get the same
   digest.

`build` is pure. It reads no files, opens no stores and makes no network
calls. Opening the backends is a separate step that can fail per mount and
reports which mount failed.

## 3. Bindings and the operator's config

An operator maps need kinds and scopes to backends. The app never sees this
file, and nothing in it is part of the agreement digest:

```toml
[storage.bindings.durable_journal]
backend = "local_jsonl"          # laptop default: <world>/journal.jsonl, as today

[storage.bindings.blob_quota]
backend = "local_blobs"          # laptop default: <world>/blobs/

[storage.bindings.kv_scoped]
backend = "world_core_kv"        # today's in-journal per-world map

[storage.bindings.ephemeral_session_scratch]
backend = "memory"
max_bytes = 16777216
```

A hub operator would point the same kinds at Turso, R2 or D1. The backend
names refer to adapters that declare their semantics through
`id_store::port_adapter` profiles. The binder refuses a backend whose
profile is weaker than the need asks for (for example a journal need with
`ordering = "strict_chain"` against a backend that cannot promise a single
writer), so the operator learns about the mismatch at session open, not
after data is written.

Moving a world from a laptop to a hub changes this file and nothing in the
app. That is the Track B requirement, met.

## 4. Scopes and partitions

| Scope        | Partition key                     | Visible to                          |
| ------------ | --------------------------------- | ----------------------------------- |
| `world`      | `world_id`                        | every session of the world          |
| `user`       | `user_id`                         | that user's sessions in any world   |
| `world-user` | `(world_id, user_id)`             | that user's sessions in this world  |
| `session`    | `(world_id, user_id, session_id)` | one session; dropped when it closes |

The binding prepends the partition key inside the backend (a key prefix,
a directory, a table column). The guest addresses `kv.get { key: "x" }` and
cannot name the prefix, so it cannot reach another partition. This is the
`/tmp` example from "The Use of Name Spaces in Plan 9", done with a key
prefix instead of a per-process file server.

`user` scope across worlds is the widest grant and is disclosed as such in
pre-flight, matching `cap_agreement`'s ranking.

## 5. Composition: Embed and Integrate

- **Embed** (`CompositionMode::Embed`): the child's table is built from the
  child's own agreement, starting empty. Nothing from the host's table is
  inherited. This makes the "isolation boundary violation" rule in
  `composition_purity` hold by construction rather than by a per-call check.
- **Integrate** (`CompositionMode::Integrate`): the members share one table,
  built from the union of their agreements. Integrate already means
  "capabilities upsert into one profile", and #21484 restarts an Integrate
  group together, so a shared table matches the existing semantics.

A host can pass a child a mount explicitly (for example a read-only view of
`/assets/<name>`), and only as a narrowed copy: read-only, the same or a
narrower partition, and recorded in the child's table digest.

## 6. Union mounts for assets

```text
/assets/sprites = Union [
  before: UserOverlay { blob set, validated }        // optional
  after:  AppDefaults { content-addressed, read-only }
] create_into: none
```

- Lookup goes through the layers in order and returns the first match.
- `create_into` names the one writable layer, like `MCREATE`. For assets it
  is `none`: no session writes into a union.
- A user overlay is admitted only after validation against the app's asset
  constraints (format, dimensions, byte ceiling), which belongs to Track F.
  An overlay that fails validation is not mounted, and the defaults still
  serve.
- The overlay set is part of the table digest, so a replay or a peer sees
  the same asset bytes.

## 7. Revocation and epochs

Unmounting is the one revocation switch, in the sense of E's membrane:
removing `/net/http/api.example.org` ends every later fetch to that host for
the session, whatever the guest holds. Each change bumps `epoch`. A provider
call that began under an older epoch and completes after the change is
answered with `CapError::denied_with("revoked")` (an existing `Denied` code with a fixed reason) instead of its result, so an
in-flight request cannot outlive the grant it ran under. Long-lived client
providers (the F13.7 broker) carry the epoch they began under for the same
reason.

## 8. The static-binding tension

The composer design (§3.4) is clear that a Roc app is bound to one platform
at compile time and that no platform changes under a running app. The
table respects that. The platform fixes which effects the guest can call at
all; the table decides, per session, which of them reach anything and
where. A platform built with `http.fetch` can run a session whose table
mounts no HTTP host at all, and every fetch then fails closed. The reverse
cannot happen: no table can make a platform without `http.fetch` fetch.

This keeps the one property the composer depends on (the union property:
the surface is exactly the selected caps) and adds the one property Track B
needs (where each live effect lands is an operator decision made at session
open).

## 9. Pre-flight disclosure

The client's pre-flight view already shows the agreement. It gains the
table's shape: each mount path, its port, its scope and its limits, with the
concrete backend withheld. A user sees "this world can fetch from
`api.weather.gov` and keeps files per world and per you", not "this world
uses Turso". `table_digest` is shown with the agreement digest so a later
change of either is visible to the change-notice machinery.

## 10. Slices

1. **Pure table in `id-caps`.** Add `id_caps::namespace` with `MountPath`,
   `Mount`, `MountTable`, `build` and `table_digest`. Inputs are
   `EvalOutcome::Satisfied`, `StorageNeeds`, an operator binding map and a
   `SessionKey`. No store is opened. Unit tests only.
2. **Route dispatch through the table with no behaviour change.** Build the
   table when a world session opens, with the default bindings in §3 that
   reproduce today's stores. Resolve `kv.*`, `blob.*` and `http.fetch`
   through it. Derive `limits.http_fetch_hosts` from the mounted hosts.
   Existing world tests must pass unchanged.
3. **Bind storage needs.** Read `[storage.bindings]` from the operator's
   config, check each binding against its `port_adapter` profile, and report
   unbound required needs as a pre-flight shortfall. Mount journals, blobs,
   kv and scratch by need name.
4. **Scoped files.** Give `fs.sandbox.read` and `fs.sandbox.write` an
   executor behind `/store/files/<scope>`, with path confinement done the
   way `id-web`'s `walk_confined_path` and `confine_temp_dir` already do it,
   and remove them from `STAGED_NO_EXECUTOR`. Coordinate with #21498, which
   owns `fs.scoped` and `fs.host.explicit`.
5. **Union asset mounts.** Add `/assets/<name>` with read-only app defaults
   and an optional validated user overlay. Depends on Track F's validation
   rules.
6. **Embed and Integrate derivation.** Build embedded children's tables
   empty and share one table across an Integrate group. Lands with or after
   the compound-part lifecycle work in #21484.

## 11. Verified when

1. `build` with an empty agreement and no needs returns a table with only
   `/surface/primary`, and every catalogue request against it fails with
   `CapError::unknown()`.
2. `build` is deterministic: the same inputs in any map order give the same
   `table_digest`, and changing a backend name in the operator config leaves
   the digest unchanged.
3. An `http.fetch` grant narrowed to two hosts mounts exactly two
   `/net/http/*` paths, and a fetch to a third host fails closed.
4. After slice 2, the existing `id-worlds` kv, blob and http.fetch tests
   pass with no edits.
5. Two sessions of the same world under `world-user` scope, for two users,
   write the same key and each reads back only its own value.
6. A required `durable_journal` need with no operator binding produces a
   pre-flight shortfall naming the need, and the session does not open.
7. A binding whose `port_adapter` profile cannot meet the need's ordering
   is refused at session open with the need and backend named.
8. Unmounting `/net/http/<host>` while a fetch is in flight makes that
   fetch complete with `CapError::denied_with("revoked")`.
9. An embedded child whose own agreement grants nothing cannot reach any of
   its host's mounts.
10. A user overlay that fails asset validation is not mounted, and lookups
    return the app default bytes.

## Open questions

- **Need name in requests.** Slice 2 can keep the single `default` need per
  kind. Apps with several named needs of one kind need the need name in the
  request; that is a catalogue argument change (`kv.get { need, key }`) and
  should ride a provider version bump rather than an ad hoc field.
- **`user` scope across worlds.** Letting one world read data another
  world wrote under `user` scope is a cross-world channel. The table makes it
  explicit and disclosable; whether to allow it at all by default is a
  policy choice for the ceiling, not for this design.
- **Hub sharding.** On a hub, a session's mounts may land on different
  nodes. The table is the natural place to record placement, but placement
  belongs to the hosting design, so this record leaves `Binding` opaque.

## References

- Issue #21473; research
  `doc/2026-12-02T19-30-00Z_research_track-a-history-prior-art/README.md`
  §5.4 and §5.5.
- #14056 feature composition; #21498 storage needs and scoped files;
  #21484 compound-part lifecycle; #18437.
- `doc/2026-11-24T02-45-34Z_design_roc-platform-composer` §3.1 and §3.4.
- Rob Pike et al., "The Use of Name Spaces in Plan 9",
  https://9p.io/sys/doc/names.html.
