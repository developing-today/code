# Compact ID links, draft 1

**14 December 2026 · Proposed application profile · `compact-1`**

Use `id:checkers` to look up a familiar name on this device. Share `id:app/checkers` to ask for the Checkers app in the recipient's catalog. Share a full address and a verified revision when the recipient must get the same object or release. A name can be stable in spelling while its binding changes. A digest can be stable while its data becomes unavailable.

This draft specifies two contracts, **what to write** and **what to recognize**. A reader can recognize more than a writer generates. Recognizing a string never implies permission to fetch, run, publish, join, sign or grant anything. This is an internal scheme profile. It makes no claim to global ownership of the scheme or to Android routing every custom URI to a particular app.

## 1. Select the grammar before resolving

| Input                                               | Interpretation                                                                                                                               |
| --------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------- |
| `id://home/notes/v1/array/b.intro`                  | Existing native authority form. Deliver the original spelling to the caller's selected codec.                                                |
| `id:app/checkers`                                   | Compact typed request. Resolve through the chosen registry.                                                                                  |
| `id:checkers`                                       | Local search. The installed catalog can prefer the exact app slug. A general resolver can present both the app and a contact named Checkers. |
| `id:u/Check`, `id:user/checkers`, `id:app:checkers` | Reader spellings. Restrict candidate kind before doing any name or prefix search.                                                            |
| `id:checkers?prefix=asd`                            | Intersect a local lookup with an ID prefix. The example assumes a registry with IDs starting with `asd`.                                     |
| `id:checkers#asd`, `id:checkers@qwer`               | Inert in this profile. Neither form selects a revision.                                                                                      |

Detect a double slash immediately after the scheme **before** compact tokenization, decoding, or the compact size limit. An authority form stays in its original protocol. If its codec is unknown, keep it inert. Never fall through from a failed parse to a more permissive codec. In particular, distinguish the following native contracts.

- [V1](../crates/id-core/src/id_uri_parse.rs) uses a preselected resolver alias, namespace and typed array or content path. It forbids queries and fragments. A null slot `~` differs from an empty byte slot `b.`.
- [The general URL layer](../crates/id-core/src/id_uri.rs) defines its own host and namespace normalization. Parsing a URL does not select its handler.
- [D1](../../../doc/2026-11-25T01-20-40Z_design_id-apps_d1_id-uri-scheme/2026-11-25T01-20-40Z_design_id-apps_d1_id-uri-scheme.md) proposes `/v2/obj/`, `/v2/head/` and [`/v2/set/`](../../../doc/2026-11-25T01-20-40Z_design_id-apps_d1_id-uri-scheme/slice-2-collection-form.md). The [Rust v2 parser](../crates/id-core/src/id_uri_v2.rs) checks a subset of that contract. Its acceptance alone cannot establish a valid graph query. D1 query hints are outside identity. Compact constraints below must survive every hop.

Preserve existing [discussion target strings](../../id-explorer/community/discussion.mjs) and [graph source records](../../id-explorer/src/graph.mjs), including `id:catalog`, `id:sprite/v1/catalog` and `id:public/…`. Reserve the bare token `catalog` for the existing graph source. A target in a post is data. Do not rewrite signed bytes, deduplicate rooms by today's alias bindings, or automatically follow old labels. A raw graph key `content/raw-blake3-256.…` and the text `id:content/raw-blake3-256.…` may already have distinct threads.

## 2. Writer contract

Write `id:<kind>/<target>` with a lower-case scheme, one kind, one target and optional named constraints. Canonical encoding gives one spelling of the **request**, not a universal key for every result it could yield. Use a resolved stable ID when copying a reference. Never export a private nickname, partial match, user-selected resolver list or access credential in its place.

| Kind      | Writer's target                                          | Meaning                                                                                  |
| --------- | -------------------------------------------------------- | ---------------------------------------------------------------------------------------- |
| `app`     | Slug matching `[a-z0-9][a-z0-9_-]{0,63}`                 | App in the selected catalog. The app and its current build differ.                       |
| `user`    | `u-` and 64 lower-case hex digits, except all zeroes     | Exact public ID. Display names, portraits and colors are labels.                         |
| `page`    | 32 lower-case hex digits                                 | Page in the selected service. Recheck access as the current viewer.                      |
| `content` | `raw-blake3-256.` and 64 lower-case hex digits           | Exact digest under the named hash profile.                                               |
| `graph`   | Graph token matching `[A-Za-z0-9][A-Za-z0-9._~-]{0,127}` | Exact object in that graph. For a Launchpad content key, use the token after `content/`. |

Encode normalized NFC target text as UTF-8. Leave ASCII letters, digits and `-._~` literal. Encode other bytes as uppercase `%HH`. A space becomes `%20`. Reject invalid or lossy Unicode. Do not shorten a pasted name or hash to meet a limit. The generated compact request must fit in 1,024 ASCII bytes including its scheme and query. All target kinds defined for this writer currently use ASCII tokens. Percent-encoded names are most useful for local reader input.

Emit each supported constraint at most once, in the following order. Separate the first with `?`, subsequent ones with `&`, keys from values with `=`. Omit absent fields. Do not emit empty fields, unknown keys, or constraints the writer lacks semantics for.

| Key      | Value                                   | Required effect                                                                                                                                                          |
| -------- | --------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| `ns`     | Kind-shaped registry name               | Restrict lookup to this configured namespace. No fallback to another namespace.                                                                                          |
| `prefix` | 3–128 characters from `[A-Za-z0-9._~-]` | Exact case-sensitive prefix of the candidate's public ID token. Useful for interactive disambiguation. Replace a confirmed short selection with its full ID for sharing. |
| `rev`    | Full `raw-blake3-256.` token            | Require this verified revision of this entity. Never substitute the latest version, the first matching digest prefix, or an unrelated object with those bytes.           |
| `app`    | App slug                                | Require the selected application as context for the target.                                                                                                              |
| `view`   | Kind-shaped label                       | Request a registered presentation or collection within that context.                                                                                                     |
| `rel`    | Kind-shaped label                       | Request a registered graph relation for that view.                                                                                                                       |

Launchpad's `formatIdLink` emits only `ns`, `prefix`, `rev`, `app` and `view` in that order (serializing validated full ASCII targets and values verbatim without percent-encoding, and rejecting `rel` or unknown keys as `unsupported`). A typed user link can pair `app` (a slug of up to 48 characters) with `view=profile`; this view accepts neither `rev` nor `rel`, and other combinations involving `app`, `view` or `rel` throw `SyntaxError` with `code: "unsupported"`. A constraint is mandatory if present. There is no “ignore unknown query keys” mode. If a client cannot enforce the complete request, preserve it for a capable reader and decline to open it. A UI may offer **Open the base object separately** as a new, explicit action, never to bypass an ID, scope or revision constraint.

## 3. Reader contract

The compact input is visible ASCII, with no trimming, URI repair, backslash conversion, implicit base URL, relative path or form decoding. Split delimiters while still encoded. Decode each component exactly once as strict UTF-8. Reject malformed escapes, control bytes, bidi controls, lone surrogates, dot segments, and delimiters smuggled into tokens. Do not turn `+` into a space. Query keys are literal lower-case ASCII.

```text
scheme      = "id:"                               ; case-insensitive on read
request     = scheme selector [ "?" pair *( "&" pair ) ]
selector    = token | kind "/" token | kind ":" token
kind        = [a-z][a-z0-9-]{0,62}
pair        = key "=" value                       ; section 2
token       = one or more unreserved ASCII characters or %HH escapes
```

After decoding and NFC, a token has 1–128 UTF-8 bytes. It starts with a Unicode letter or number. Subsequent characters can also be combining marks, ASCII spaces or `._~-`. A final space is invalid. The reader recognizes `u` as an alias for `user`. Bare tokens and typed names can be searched, even though canonical writers use typed IDs. Typed app slugs and graph keys always match **exactly**. Removing Checkers must never make `id:app/checkers` launch Checkers2. A successful alias lookup does not retroactively change the input.

- Treat full IDs as exact identifiers. A missing or malformed reserved ID cannot redirect to an identically named account. In user lookup, `u-` followed by 1–63 lower-case hex digits is an ID prefix. Similarly, `raw-blake3-256.` plus 1–63 lower-case hex digits selects a content prefix. Include the complete `u-` or `raw-blake3-256.` tag in those comparisons. To enter a user starting with `012`, type `id:u/u-012`. Use a full digest in `rev` even when the entity itself was found by prefix. Full reserved user ID spellings require the exact shape in section 2.
- Compare names in NFC with ASCII case ignored. Never case-fold IDs, remove punctuation, or apply fuzzy matching to choose a destination. Labels which look alike must remain distinguishable by kind, full ID, namespace and provenance.
- Reserve `@` for future syntax. A fragment, if supported by a future representation, is local per [RFC 3986 §3.5](https://www.rfc-editor.org/rfc/rfc3986#section-3.5). Never use it to select identity, a server, a version or access rights. Compact draft 1 writers omit it and readers decline it.
- Unknown kinds, multi-segment paths, `id://` authority forms, `#` or `@` characters, bare `id:catalog`, or unsupported parameters are inert (`code: "unsupported"`). An unsupported request may be displayed literally as escaped text; never reinterpret it as a name or a network address. Inputs over 1,024 bytes, non-visible ASCII, `\`, empty or repeated `?` queries, malformed `u-` targets of length `>= 66`, malformed `raw-blake3-256.` targets, duplicate constraints, and secret-bearing query keys (`cap`, `capability`, `secret`, `token`, `password`, `auth`, `key`, `credential`, plus any percent-encoded key since keys must match literal lower-case ASCII) fail with `code: "invalid"` without echoing the pasted URI.

## 4. Resolver contract

1. **Take a snapshot.** Bind the current viewer and their chosen policy to the local index, approved catalogs, private contacts, default server and any opted-in peers. Use the existing [namespace resolution context](../../../doc/2026-12-11T16-30-00Z_design_namespace_resolution_context/2026-12-11T16-30-00Z_design_namespace_resolution_context.md) where available. Include registry generation, authority, handler and schema version in cache identity. Check lease freshness and permissions separately on use.
2. **Choose sources locally.** A device may remain offline, use a single service, or search a configured group. Names in the URI never add servers. Keep pet names on the reader's device or in its authorized private index. Do not forward aliases, ambiguous prefixes or reading history to arbitrary peers. Permit remote lookup only for allowed query classes and destinations. Bound fan-out, elapsed time, bytes and hops. Track visited peers. Never silently expand a failed namespace lookup.
3. **Collect eligible candidates.** Apply viewer visibility, kind, namespace and request constraints before counting. Match exact ID, exact name or a case-sensitive ID prefix of at least three characters. A typed full ID excludes all name and prefix matches. Compare the token portion of graph and content keys without the storage prefix `content/`. Keep verified identity and provenance separate from display metadata. Coalesce replicas only when they agree on the same stable binding, including revision when requested.
4. **Resolve ambiguity deliberately.** For an untyped exact app slug a catalog-first policy may prefer its unique exact app. Otherwise present distinct eligible matches for explicit choice. Never take the fastest response. Missing peers or truncated indexes can make a match provisional. Mark incomplete results and require confirmation for short inputs before acting on them. A unique prefix today can become ambiguous tomorrow. Store a confirmed full binding, warn about later rebinding, and let users inspect or reset the choice.
5. **Open read-only.** Validate any digest against the correct bytes and verify the binding to the requested entity. A pin does not retain deleted data. Recheck authorization before rendering, including previews and associated activity. Coalesce hidden, expired, absent and pruned targets to `unavailable` for an unauthorized caller. Reveal a stale revision or tombstone only where already authorized. A custom-scheme intent or verified HTTPS handoff carries a request, never trust in the sender.

### Local result vocabulary

The compact resolver (`resolveIdLink(input, candidates, { prefer, profileApps } = {})`) takes a viewer-filtered candidate list and returns `{ status, matches, link }` for `resolved` (one local match), `ambiguous` (several), and `missing` (none in the supplied list), or `{ status, matches: [], reason }` for `unsupported` (grammar or required feature cannot be honored, including `app` absent from `profileApps`) and `invalid` (parse failure). Exact 32-hex `page` targets match exact `page` IDs only, and `prefer: "app"` narrows untyped matches only when an exact `item.kind === "app" && item.id === link.target` candidate exists. Match order never supplies authority. The local `missing` status asserts nothing about network availability, remote existence or authorization.

A metadata match on `rev` is only a preliminary filter. Before opening a pinned result the caller verifies its bytes or an authenticated binding under the declared profile. Never hash a decoded payload to check a descriptor ID. In Launchpad, use [the graph codec](../../id-explorer/graph/pack.mjs) for descriptor IDs. An app name or version string alone cannot establish this binding.

### Concrete graph and app extensions

`id:user/checkers?app=checkers&view=profile` selects the user named Checkers in the context of the Checkers app. The Store requires one visible built-in app with that exact slug. The general resolver must opt into the view by supplying a set of registered app IDs in `profileApps`. Without a handler, the link stays inert. The Store looks up private nicknames only on request. Copying a match replaces the nickname or prefix with the full user ID and retains the app and view.

After confirmation, Launchpad opens the profile with the selected app's display-name settings. The profile links to the Store listing and the general profile. Recent activity still spans apps subject to the viewer's permissions. Game-specific history and replay views are future extensions. Changing the installed app cannot change the selected user.

For a message by that user, select the exact visible message ID first. For example, the following proposed view lists forum posts that **quote** one message.

```text
id:graph/raw-blake3-256.0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef?view=forum&rel=quote
```

Use the incoming `quote` edge and forum membership. [Launchpad's public graph](../../id-explorer/src/graph.mjs) already indexes `quote_id` and accepts a `quoting` filter for room queries. Direct comments, replies and references are [distinct edges](../../id-explorer/community/action-record.mjs). A broader “about” view must declare which ones it includes, direction, depth, deduplication and pagination. A contact's name alone cannot identify a particular message. Never splice arbitrary query text into storage operations. Complex reusable queries belong in versioned, bounded graph sets such as D1's `set/` form. Live sets vary by viewer and time. Use an authorized content-addressed snapshot to reproduce exact results.

## 5. Compatibility and rollout

[Willow URIs](https://willowprotocol.org/specs/uris/) are a proposal for entries and areas. This draft follows the [R1 review](../../../doc/2026-11-25T01-10-34Z_research_id_apps_r1_willow_uri_review/2026-11-25T01-10-34Z_research_id_apps_r1_willow_uri_review.md) and D1 in keeping the distinction between an exact object and a collection, requiring digest equality even after pruning, and separating identity from routes. Willow namespace and subspace codecs are parameterized. [Willow’25](https://willowprotocol.org/specs/willow25/) gives concrete encodings. They do not establish equivalence to Launchpad accounts. Preserve Willow links for a Willow handler. Leave ordered transport hints and byte ranges to their native profiles. Compact links never grant authority to fetch a supplied endpoint.

Adopt the overlap rule from [KDL 1](https://kdl.dev/spec-v1/) and [KDL 2](https://kdl.dev/spec/). If two reader versions accept a string, both must produce the same semantic request. Test this **before** lookup so changes to catalogs, viewers and availability do not masquerade as syntax changes.

- Register new kinds, digest profiles, view names and relation semantics additively. Each entry records an owner, field grammar, canonical examples, negative cases, privacy rules and stable meaning. Never recycle names. Unsupported features fail closed. A new entity type alone does not require a grammar change.
- Reserve the currently invalid `id:/v2/…` family for a possible future incompatible compact grammar. Readers must support that grammar explicitly. Do not overload an old unversioned input, try unrelated parsers after a rejection, or add a query flag that an old reader could discard.
- Ship readers before writers. Keep an option for earlier clients to receive ordinary verified HTTPS links. Exercise old and new readers against [shared examples](id-uri-vectors.json) and the [native URI corpus](../hosted-worker/test/id-uri-vectors.test.ts). Require canonical round trips, idempotent encoding, unchanged old successes and inert unsupported variants. Then enable new generation per destination. Roll back by stopping new writes while retaining readers.
- Keep the original reference beside any locally resolved binding. Migrate only on explicit request when a single verified target can be represented without losing constraints. Never batch-rewrite historical graph objects, posts, signatures or QR contents.

In the shared vectors, `read` lists normalized selectors, `reject` malformed input, and `inert` unsupported input. The empty kind denotes a local search. Each resolution case uses zero-based indices into the synthetic, already-authorized candidate list.

The [compact codec](../../id-explorer/community/id-links.mjs) and [tests](../../id-explorer/test/id-links.test.mjs) define Launchpad's initial subset. Namespace federation, remote trust, automatic Willow conversion and game replay views are design contracts here. They are not implied by parsing their syntax.

### Repository lineage

[Namespace model #9116](https://github.com/developing-today/code/issues/9116) · [Authority and encoding #9117](https://github.com/developing-today/code/issues/9117) · [Willow review #13884](https://github.com/developing-today/code/issues/13884) · [Graph URI design #13886](https://github.com/developing-today/code/issues/13886) · [Pet names and upstream resolution #21508](https://github.com/developing-today/code/issues/21508) · [Portable codecs #22872](https://github.com/developing-today/code/issues/22872)

## Plaza, Web Wasm, and Stdio ABI Cross-References

Apps and worlds addressed by `id:` links execute under the pinned Roc platform ABI contracts:

- **Plaza Wasm ABI (`roc-world`):** [`examples/roc-world/ABI.md`](../examples/roc-world/ABI.md) specifies exported linear `memory` and the 16 `plaza_*` host/guest symbols implemented across [`examples/roc-world/host/src/host.zig`](../examples/roc-world/host/src/host.zig), [`examples/roc-world/platform.roc`](../examples/roc-world/platform.roc), and [`crates/id-worlds/src/sandbox.rs`](../crates/id-worlds/src/sandbox.rs).
- **Web Wasm ABI (`roc-web-wasm`):** [`examples/roc-web-wasm/ABI.md`](../examples/roc-web-wasm/ABI.md) specifies exported linear `memory` and the 14 `web_*` exports implemented across [`examples/roc-web-wasm/host/src/host.zig`](../examples/roc-web-wasm/host/src/host.zig) and [`examples/roc-web-wasm/platform.roc`](../examples/roc-web-wasm/platform.roc).
- **Stdio platform (`roc-stdio`):** [`examples/roc-stdio/platform.roc`](../examples/roc-stdio/platform.roc) exposes the 3 pure guest entrypoints (`roc_init`, `roc_update`, `roc_view`).

## Capability, Schedule, and Exchange Cross-References

- **Capabilities & wants protocol (`id-caps`):** [`pkgs/id/crates/id-caps/WANTS_PROTOCOL.md`](../crates/id-caps/WANTS_PROTOCOL.md) specifies the capability and want negotiation contract paired with `id:` app and world links.
- **CI schedule coverage:** [`.github/workflows/id-check.yml`](../../../.github/workflows/id-check.yml) (`41 8 * * *` / daily `08:41 UTC` + `workflow_dispatch`, `5–60 min` per-job timeouts) executes the `pkgs/id` verification matrix, tracked in [`doc/fleet-schedule-registry.md`](../../../doc/fleet-schedule-registry.md).
- **Patch-series exchange contract:** [`doc/living/patch-series-exchange.md`](../../../doc/living/patch-series-exchange.md) governs producer/consumer delivery for living specification updates.
