# Launchpad Atlas ceiling — the per-user filter, built on Atlas's classification

Supplement to the PM unified-search design record (#30595).
Tracking issue: [#30921](https://github.com/developing-today/code/issues/30921) ·
Classification expansion issue: [#30923](https://github.com/developing-today/code/issues/30923)

Order: Drew, 2026-12-24 15:56 CST — "In the id launchpad atlas
filters should restrict to public data in GitHub and internal data
from the graph and the users profiles chat forums comments apps
and so on." Key factor, 15:59 CST: **"atlas has classification
built in — you should expand on that."**

So this filter is a _policy over the existing classification_, not
a new tagging scheme. Nothing here invents a parallel label.

## 1. The classification that already exists

| Built-in piece        | Where                                                                          | What it says about a chunk                                                                                                                                                                                               |
| --------------------- | ------------------------------------------------------------------------------ | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| Sensitivity ladder    | `atlas-core/src/filters.rs` (`Sensitivity`), stored on chunks / session labels | `public` (shareable) < `internal` (personal) < `private` (local-only) < `sensitive` (secret-bearing). Missing/unknown resolves to `sensitive` — fail closed (`disclosure.rs::chunk_classification`).                     |
| Exclusion disposition | `classification.rs` (`ClassificationDisposition`)                              | `excluded_personal_life` is ineligible in **every** disclosure context, including the owner's own local surface.                                                                                                         |
| Store / tier model    | `atlas_manifest` per shard; `atlas-core/src/shards` (`Tier`)                   | Every shard is a store in a tier: `public`, `internal`, or `secret` (`atlas-core-<tier>-<topic>-<nn>`). The hosted surface's `personal` ceiling never opens the secret tier (`atlas-core-secret-*`).                     |
| Manifest dimensions   | `classification_manifest` + `generic_labels` (#6228)                           | A store's manifest declares filter dimensions; `generic_list` dimensions are stamped per session and matched by decoded element, never string matching. Built-in dimensions: kind, client, topics, projects, created_at. |
| Disclosure contexts   | `disclosure.rs` (#12404)                                                       | Destination-side ceilings that intersect the caller's grant at the output boundary: fleet-internal ≤ private, hosted-per-user ≤ internal, public-surface ≤ public, local-owner ≤ sensitive.                              |
| Corpus scope          | `Filters.corpora` (#16880)                                                     | Staging-unit ids, enforced at shard selection (filter-before-rank), echoed as `effective_corpora`, and part of every cache key.                                                                                          |

## 2. Drew's three classes, in classification terms

A Launchpad search (destination: the signed-in user's own
Launchpad) may return a chunk **iff** its effective classification
satisfies exactly one of:

| Class              | Predicate over built-in classification                                               |
| ------------------ | ------------------------------------------------------------------------------------ |
| **public-github**  | source class = GitHub **and** sensitivity = `public`                                 |
| **graph-internal** | source class = ID graph **and** sensitivity ≤ `internal`                             |
| **own**            | stamped owner = the requesting user's graph identity **and** sensitivity ≤ `private` |

…**and** it is not `excluded_personal_life`, **and** its
sensitivity is not `sensitive`. The secret tier is excluded twice
over: no class admits `sensitive`, and the predicate runs on the
chunk's own classification regardless of which store served it, so
a mis-tiered chunk in an internal store still fails closed.

**Source class** is derived from built-in signals, in order:
(1) the shard provenance the fan-out already records per candidate
(`candidate_corpora` → the store's `atlas_manifest` identity —
GitHub stores vs graph stores are distinct stores);
(2) the session's stamped `client`/`kind` labels, which the ingest
legs set per source. An unrecognized source is **no class** — it
admits nothing on its own (it can still be the user's own data via
the owner predicate, because the owner stamp is itself
classification; see §3).

## 3. The expansion: ownership as a classification dimension

The built-in classification does not record _whose_ a session or
chunk is. That is the one gap, and it is filled by expanding the
classification itself (#30923), through the manifest system's own
mechanism:

- A new manifest dimension **`owner`** (`generic_list`, `exact`),
  stamped per session into `generic_labels` at ingest: the ID leg
  stamps the event author's graph key; the GitHub legs stamp the
  author's login; other legs stamp the identity they already
  attribute the session to, or nothing.
- The name is reserved in code (`atlas_core::launchpad::OWNER_DIMENSION`)
  so no store manifest can give it a second meaning.
- **Fail closed:** no stamp = ownerless = never anyone's own data.
  Backfill only where provenance already records the identity;
  owners are never inferred from content.

Until a store is stamped, its own-data class is empty. That is the
correct interim behavior, and it is stated on every Launchpad
answer the service computes (the envelope's filter summary names
the scope), never silently.

## 4. Enforcement — in the Atlas search path

Enforcement lives where disclosure contexts already enforce:
**the output boundary of `atlas_core::run_search`**, which every
surface (service, CLI, Worker through the service) passes through,
and which applies to cached and paged payloads alike because they
all derive from the one filtered candidate set.

- `SearchOptions` gains `launchpad: Option<LaunchpadScope>`,
  where `LaunchpadScope` carries the requesting user's graph
  identity. Absent = every existing caller's behavior, byte for
  byte (the parity envelopes are untouched).
- When present, a candidate is permitted **iff**
  `LaunchpadScope::admits(facts)` — facts being the candidate's
  effective classification (`chunk_classification` over its detail
  row), its source class (§2), and its stamped owners (a new
  `SearchBackend::chunk_owners` read over `generic_labels`; a
  backend that cannot read them returns none, which fails closed).
  The predicate supersedes the context∩grant intersection for
  this surface: it is strictly narrower than `hosted-per-user`
  for shared content, and its one widening — the owner's own
  `private` content — is the owner-equivalent case the context
  table reserves for `local-owner`, restricted to chunks stamped
  with the requester's own identity.
- **Full-content payloads are withheld under a scope** (parent
  message text, hydration): they carry text beyond the classified
  chunk, and the span filter classifies by sensitivity only, so —
  exactly as `public-surface` already does — an output that cannot
  be safely filtered is withheld, not leaked. Snippets (the
  admitted chunk's own text) are the served unit.
- **Filter-before-rank outer bound:** the service sets a scoped
  request's effective ceiling to at most `private`, so the branch
  queries' existing sensitivity clause (NULL never passes) prunes
  the secret tier before ranking; the boundary predicate does the
  per-class work. A service client may state a Launchpad user
  **only** if its config carries the launchpad grant — otherwise
  the request is refused, never silently unscoped.
- **Identity is key material everywhere:** the service's
  computation/cache key and the atlas-search Worker's query key
  both include the scoped user (the corpora-scope rule, #16880:
  a result computed for one scope must never serve another). The
  service echoes `effective_launchpad_user` on the page, and the
  Worker verifies the echo before serving or caching, exactly as
  it verifies `effective_ceiling` / `effective_corpora` today.
- **Identity source:** the Launchpad app states the signed-in
  user's graph identity (the identity its session already holds
  from sign-in) through its door; the door states it to the
  atlas-search Worker only under the door's `launchpad`-scoped
  caller token. Each hop is a fleet-internal trust hop of the same
  shape as the existing hosted-per-user path. Hardening —
  id-hosted-issued identity tokens the door verifies instead of an
  app assertion — is recorded on #30921 as follow-on; it changes
  who may _assert_ an identity, never what Atlas _enforces_ for
  one.

## 5. Fail-closed edge cases (the negative-test list)

1. User B's private chat/comment — owner ≠ requester, class own
   fails; source classes don't admit private → **withheld**.
2. User B's internal forum post in the graph — admitted, and that
   is correct: graph-internal is a named class; the exclusion in
   Drew's spec is other users' _private_ content.
3. A secret-tier chunk, however it reached the candidate pool
   (mis-tiered store, stale cache) → sensitivity `sensitive` →
   **withheld**.
4. A chunk with no sensitivity (NULL / unrecognized) → resolves
   to `sensitive` → **withheld**. Untiered is not public.
5. A chunk with no owner stamp claimed as own data → **withheld**.
6. A GitHub chunk at `internal` sensitivity → public-github
   requires `public` → **withheld** (it is not public data).
7. An `excluded_personal_life` chunk owned by the requester →
   **withheld** in every context, this one included.
8. A request stating a Launchpad user from a client without the
   launchpad grant → **refused** (no unscoped fallback).
9. A cached page computed for user A must never serve user B —
   the user is in both cache keys; the Worker additionally
   verifies the `effective_launchpad_user` echo.
10. A service that ignores the scope and echoes the wrong user
    (or none) → the Worker fails the request (502), never serves.

## 6. What this slice lands, and what remains

Lands with #30921: the proto field + echo, the atlas-core policy
and boundary enforcement with tests, the service grant + key
threading (both byte-parity copies), the Worker threading + echo
verification, the door's launchpad scope, and the Launchpad app's
search client call path.

Remains, tracked: owner stamping at ingest + backfill (#30923 —
without it the own class is empty on legacy stores); identity-token
hardening (#30921); the Launchpad search UI surface itself, if the
app has no seam for it yet — the client call path lands either way
and the supplement's PR notes state which.

## 7. As built, and deploy notes

Two refinements of section 4, stated plainly. The Worker keys
scoped answers under a new key schema (6) that binds the user;
unscoped key material is byte-identical to before. And the
scoped request's ceiling on the wire is the pool bound
(`secret-bearing`): the service clamps it to the calling
client's cap and the Worker verifies the reported effective
ceiling, so a service whose cap has not been raised fails
scoped searches loudly (502) rather than silently narrowing
the own-data class.

Deploy notes (operator steps, in order): (1) the search
service's config for the atlas-search Worker's client
(`cf-worker`) gains `launchpad: true` and `ceiling_cap:
secret-bearing` — the Worker still pins `personal` for every
unscoped surface, and only scoped requests ask for the wider
pool bound, which the scope predicate then decides; (2) the
pm-search door's caller table gains a token row scoped
`launchpad:search`, vaulted as the Launchpad app token;
(3) Launchpad builds that enable the feature pass
`-PlaununchpadAtlasDoorUrl` / `-PlaununchpadAtlasDoorToken`.
Until (1)–(2) land, scoped searches fail closed at the door or
the Worker verification — never unscoped.

UI hook, as built: the app's only search box filters the local
catalog, so the client call path (AtlasSearch + the AppSession
identity) lands without a UI surface; wiring it into one is the
remaining app work, recorded on #30921.
