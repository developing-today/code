# Purity levels: what an app may depend on, and what a re-run needs

_Track G of the ID research fan-out ([#18437](https://github.com/developing-today/code/issues/18437)), written 2026-12-03 against `main` at `feef64b0b8`. The commissioning prompt is [`doc/2026-12-02T18-50-08Z_design_id-research-fanout-prompt/PROMPT.md`](https://github.com/developing-today/code/blob/main/doc/2026-12-02T18-50-08Z_design_id-research-fanout-prompt/PROMPT.md). Code observations name files under `pkgs/id/` and were read at that revision; nothing here was built or run. Where a statement is an inference rather than a reading, it says so._

> **Status update (2026-12-06, Phase 4; reconciled 2026-12-29):** After this snapshot, `app_level.rs` (#18744) landed upstream, and Phase 4 (`#18437`) landed the 6-level `PurityLevel` lattice (`L1Pure..L6GathererPipeline` plus fail-closed `UnscopedImpure`) with an exhaustive 92-provider bijection (`90` `PRODUCTION_CATALOG_ENTRIES` + `2` `CLIENT_CATALOG_ENTRIES`: `14` `L1Pure`, `0` `L2ReproducibleWithDeps`, `30` `L3JournalPure`, `28` `L4GraphContained`, `1` `L5FetchImpure` (`http.fetch`), `0` `L6GathererPipeline`, and `19` fail-closed `UnscopedImpure`) in [`pkgs/id/crates/id-caps/src/world_caps/purity.rs`](../../crates/id-caps/src/world_caps/purity.rs), plus the dual-vector embed/integrate evaluator (`WorldPurityVector`, `evaluate_dual_vector`, `EmbedBreach`) in [`pkgs/id/crates/id-caps/src/composition_purity.rs`](../../crates/id-caps/src/composition_purity.rs) (`IDEA-0451` / `IDEA-0615`) and purity findings in [`ceiling_audit.rs`](../../crates/id-caps/src/ceiling_audit.rs), verified in [`pkgs/id/crates/id-caps/tests/platform_conformance_kit.rs`](../../crates/id-caps/tests/platform_conformance_kit.rs) (`purity_level_provider_bijection_and_fail_closed_probe`, `r9_m4_idea_0615_shipped_catalog_purity_audit_and_declarations`). On the Roc platform side ([`ABI.md`](../../examples/roc-world/ABI.md)), [`platform.roc`](../../examples/roc-world/platform.roc) exposes 9 modules across 8 callbacks and 16 `plaza_*` exports, while [`platform-pure.roc`](../../examples/roc-world/platform-pure.roc) provides a capability-free `wasm32`-only counterpart exposing 8 modules (omitting `RocCap`), 7 callbacks (omitting `wants`), and 15 `plaza_*` exports. Pinning Wasmtime determinism options (`IDEA-0616`), building `RuntimeMemoCache` (`IDEA-0617`), `ID-PCAP-v1` phase captures (`IDEA-0620`), and promoting declared levels into `BundleManifest` / runtime hosts remain follow-up work.

## The answer first

ID already classifies purity, but only per capability, never per app. No world, library or bundle declares a level, so no client or operator can rely on one yet. The six-level sketch in the prompt is the right vocabulary, with three refinements.

- **The levels are not a chain.** Each level names a class of input that a fresh re-run must be handed. "Graph-contained" and "fetch-impure" add different classes, so neither contains the other. The level of a composition is the union of the classes, which is the maximum only once the classes are ranked for display.
- **Journal-pure is the floor of every running world, not an opt-in level.** Every host event a world program sees is journaled, including capability results, ticks, `time.now`, `random.u64` and `http.fetch` responses. Any world can therefore be _replayed_ from its module hash, seed and journal. The levels matter for _regeneration_, which means re-running with fresh inputs rather than recorded ones.
- **Outward effects are a second axis.** A notification, a post to the global stream or a portal message does not change what the app computes. It does make a re-run unsafe to repeat. A level says what a re-run needs; an effect class says what a re-run must suppress.

What already exists and can carry the levels:

- **Per-capability classification**: `Pure`, or `Impure` with one of six reasons, failing closed for any unknown name.
- **A static scan** of a Roc world's reachable capability names, which can certify a world as pure.
- **A composition algebra** for embedding (containment) and integrating (union).
- **The journal**, which already serves as the capture format for one world.
- **A content-addressed compile cache** with a determinism proof gate, which makes builds level-1 reproducible.

What is missing:

- A declared app level, checked against the scan.
- An app-declared fetch set. The `http.fetch` allowlist is operator configuration and is not journaled.
- Any provider that reads graph objects beyond the world's own state.
- A memo cache for pure calls.
- A capture format that spans several apps.
- Pinned Wasm determinism options, so bit-identical replay across machines is not yet guaranteed.

## What exists today

### Purity per capability

[`world_caps/purity.rs`][purity] classifies every registered provider. `PurityClass::Pure` means deterministic, side-effect-free, and reading no ambient or external state. `PurityClass::Impure` carries an `ImpurityKind`:

- `Nondeterministic`: wall-clock time and host entropy.
- `AmbientRead`: world, device, layout, clipboard or file state.
- `StateWrite`: durable or shared mutation.
- `ExternalIo`: network, user interruption, external execution, device output.
- `CrossAppBridge`: direct cross-app or cross-world messaging.
- `Unknown`: the fail-closed default for any unclassified, wildcard or dynamically computed name.

Fourteen names are pure: the nine platform modules (`Key`, `Screen`, `RocJson`, `RocGrid`, `RocCap`, `RocText`, `Term`, `Ui`, `Line`), `LayoutPure`, `Qr`, `Pdf`, `layout.self` and `embed.slot`. Every other production provider is impure. The match is exhaustive by construction, because its last arm maps everything else to `Unknown`. The classification landed on 2026-11-30 in `eed63f0fd`. The Roc platform's [`platform.roc`][platform] still exposes exactly those nine modules.

[`library_manifest.rs`][libman] uses the classification: a library is `is_structurally_pure` when every declared platform requirement is pure. A library with no requirements is pure as an empty set, "never a label" (#5994 §5.5).

### Certified purity from the source

[`used_caps.rs`][usedcaps] derives the capability names a Roc world can reach, from its sources (#10923, design #5998). The scan over-approximates on purpose. A capability position filled by a computed name records `<unknown>` and clears the `certified` bit. A world is `certified_pure` only when the scan is certified and reaches no impure name. This check already decides "pure" from the code rather than from a claim. It does not yet distinguish the higher levels, because it collapses every impure name into one set.

### Composition: embed and integrate

[`composition_purity.rs`][compose] defines two ways one app holds another.

- **Embed** (containment). The outer app holds only opaque slot handles and never calls into the child. `evaluate` returns the parent's profile unchanged and the child's unchanged, with `allow_direct_ipc: false`. A direct call across the boundary is refused with `isolation_boundary_violation`.
- **Integrate** (union). Pure and impure sets from both sides upsert into one profile, which both sides then carry, with direct IPC allowed. The composition is impure if either side is impure or uncertified.

A wildcard grant expands over every non-sensor provider, so `*` can never look pure. The default-home routes expose this algebra over HTTP for the layout demo ([`layout_caps.rs`][layoutcaps]). Nothing outside that demo and the TUI multiplexer consumes it yet.

### The journal is already a capture format

The world journal ([`journal.rs`][journal]) records what a program was given, not only what it did.

- `System` entries hold every host event delivered to the program (capability result, tick, presence), "so replay must too".
- [`deliver_system`][delivery] runs the program on the event, then journals it. If the append fails, the world becomes read-only ([`execution.rs`][readonly]), so live state never runs ahead of a journal that keeps accepting writes.
- A capability result refused at the fuel rate is queued, because "the side effect already ran". It is delivered later rather than re-executed.
- `KvSet` carries the value, and `BlobStored` carries the bytes with their hash. Replay refuses a blob whose bytes do not hash back, so world-local storage is self-verifying.
- `BuilderInstalled` records the module hash and the seed. `Forked` records the parent world, its module hash and the sequence it forked at.

A read-only replica restores from the verified journal and refuses every local mutation and program side effect ([`replica.rs`][replica]). This is the effect axis already enforced for one consumer: replay suppresses outward effects.

### Builds are reproducible with dependencies

The shared compiled-world cache ([`world_cache.rs`][cache], #6235) is a working example of level 1.

- The key is BLAKE3 over the platform tree hash, the source closure hash, the DLL closure hash, the compiler binary digest and the target. A per-function compile adds the function's interface hash, which covers its binding name, shape, state schema and granted capabilities.
- The seed is deliberately not part of the key, because it parameterises `init`, not the compiled bytes.
- Sharing a cached artifact across authors requires a determinism proof: the same spec compiled twice in clean directories gave identical bytes.
- Every hit re-verifies the artifact's hash before serving it.

`ModuleProvenance::SourceBuild` records the same input digests on the install ([`world/mod.rs`][provenance]), so the journal says which declared inputs produced the running module.

### Where determinism is not yet pinned

The current [sandbox engine][sandbox] enables fuel, epoch interruption, NaN
canonicalization and deterministic relaxed SIMD. Fuel limits deterministic guest
work. The epoch callback offers the scheduler a turn and continues the call;
it is not configured here as an automatic wall-clock abort. The
runtime/plain-thread fixture compares equal output and fuel for one integer
guest. This does not establish byte-identical floating-point replay across
different hardware and engine versions. See [Wasmtime’s determinism
guidance](https://docs.wasmtime.dev/examples-deterministic-wasm-execution.html)
for other settings that can affect that proof.

Today the guest loader accepts a bounded core Wasm module with declared exports
and rejects all imports. A [WIT world](https://component-model.bytecodealliance.org/design/wit.html)
can describe a component's typed imports and exports, but it does not grant
an ID capability. Keep the proposed [component profile](https://github.com/developing-today/code/issues/22853)
separate from this import-free default. Before adding a linker, test a granted
and a denied typed import against the same declared permission, then compare
the world state and journal after a host refusal or a fuel trap. A trap alone
cannot roll back an already committed host effect. Keep that acceptance
separate from the scheduler and floating-point replay checks.

## The levels, refined

Each level adds one class of input that a fresh re-run must be handed. The ranks order the classes by how far the inputs reach. They are for display; composition takes the union of classes.

| Level | Name         | A fresh re-run needs                                                     | Evidence today                                                                                    | Missing                                                             |
| ----: | ------------ | ------------------------------------------------------------------------ | ------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------- |
|     0 | Pure         | Only the call's input.                                                   | Pure platform modules; `is_structurally_pure`; `certified_pure` worlds.                           | A declared level and a memo cache keyed by content.                 |
|     1 | Derived      | Content-addressed declared inputs, and nothing found at run time.        | The compiled-world cache key and determinism proof; `SourceBuild` provenance.                     | The same contract for app outputs, not only compiler outputs.       |
|     2 | Journaled    | The world's journal prefix, plus the module hash and seed.               | `System`, `KvSet` and `BlobStored` entries; replica replay; the read-only rule on append failure. | Pinned Wasm determinism; a stated replay-equality test.             |
|     3 | Graph-scoped | A pinned snapshot of the graph objects its capabilities name.            | Cross-world reads between unisolated worlds only; no graph-read provider.                         | A provider that reads graph objects by capability at a pinned root. |
|     4 | Fetching     | Recorded responses for each declared external source.                    | `http.fetch` with an operator allowlist; results journaled as `System` events.                    | An app-declared source set; a capture keyed by request digest.      |
|     5 | Gathering    | A record of each phase: what was gathered, which pure core ran, outputs. | `ipc.*` and `portal.send` exist as bridge capabilities; no phase record.                          | The phase record format, and a pure core that it loads.             |

Every running world sits at level 2 or above, because a world has a journal. Levels 0 and 1 describe libraries, functions and builds. Inside a world, a level-0 component can still be memoised and moved between hosts on its content hash alone.

The registry's impurity reasons map onto the levels. Where a reason splits, the split follows where the input comes from.

| Registry reason    | Capabilities                                                                                                     | Level or axis                                                  |
| ------------------ | ---------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------- |
| `Nondeterministic` | `time.now`, `time.tick`, `random.u64`                                                                            | 2: the values are journaled host events.                       |
| `AmbientRead`      | `kv.get`, `blob.get`, `records.read`, `chat.history`, `players`, `players.list`, `world.info`                    | 2: world-local state that the journal reproduces.              |
| `AmbientRead`      | `device.info`, `loc.position`, `loc.watch`, `speech.*`, `client.file.read`, `clipboard.read`, `layout.inspect.*` | 4: observations from outside the world, declared like a fetch. |
| `StateWrite`       | `chat.say`, `kv.set`, `kv.delete`, `blob.put`, `blob.delete`, `schedule.*`, `clipboard.write`                    | 2: journaled world-local writes.                               |
| `StateWrite`       | `stream.post`                                                                                                    | Effect axis: visible beyond the world.                         |
| `ExternalIo`       | `http.fetch`, `net.connect`, `exec.python`, `form.result`                                                        | 4: external inputs.                                            |
| `ExternalIo`       | `notify`, `client.notify`, `speech.synthesize`, `form.present`, `form.cancel`                                    | Effect axis: outward only.                                     |
| `CrossAppBridge`   | `ipc.call`, `ipc.subscribe`, `portal.send`, `layout.integrate`                                                   | 5, and any use is an integration in the composition sense.     |

`fs.sandbox.read` and `fs.sandbox.write` are classified, but no executor for them was found at this revision, and `FileScope` says no world file capability exists yet. Place them when one is built. If sandbox contents are not journaled, a read is level 4.

**The effect axis.** Every app also carries an effect class: none, or outward. An outward effect does not change the level, because it is not an input. A re-run must not repeat it: replay suppresses it, as replicas already do, and regeneration either suppresses it or asks first. A capability can appear on both axes. `form.present` is outward, while the `form.result` it leads to is an input.

## Composition: is a world's level the maximum?

**Under integrate, yes, as a union.** The code upserts both sides' capability sets into one profile. If a level is the set of input classes it needs, the integrated set is the union, so the integrated level needs everything either side needed. Ranking the classes gives the maximum. Two caveats keep this from being a plain chain:

- A level-3 app integrated with a level-4 app needs both a graph snapshot and fetch captures, which is more than either.
- An uncertified side contributes `Unknown`, which ranks above every level. This matches the code's fail-closed rule and #10405 §10: a world that can reach any other world has unscoped capability "and is not pure in any way".

**Under embed, no.** `evaluate` leaves the parent's profile exactly as it was, because the parent holds only opaque handles. A page that embeds a level-4 weather widget in a level-0 layout is not a level-4 layout. The honest report is a vector: the host's level, plus one entry per slot. A client can show the highest entry as a headline, and must not fold it into the host's own contract. Re-running the page then means re-running each slot at its own level.

**The proof obligation this leaves.** The union argument holds only if each capability's level depends on the capability alone. The table above breaks that for `AmbientRead`, which splits by where the input comes from. The classification therefore needs a source attribute per capability (world-local, client device, external, other app), not just a reason. This is an inference from the mapping, not a reading of a design.

## Caching and memoization keyed on content IDs

The compile cache shows the pattern: a key that hashes every declared input, a determinism gate before sharing across authors, and re-verification on every hit. Each level can reuse it with its own key.

- **Level 0**: artifact hash, interface hash and input hash give the output. Per-function calls are stateful ([`world_function_host.rs`][fnhost]: each call ends with a snapshot), so for them the prior snapshot's hash joins the key and the next snapshot joins the value. Nothing else is read, so reuse is safe across worlds on one host. Reuse across hosts also needs the same execution result on both, which waits on pinned Wasm determinism (#18745); until then the key must include the engine configuration and hardware class.
- **Level 1**: the declared inputs' content hashes give the output, as the compile cache does today.
- **Level 2**: module hash, seed and journal head digest give a snapshot. Checkpoints already store snapshots, so the remaining step is to key them by the digest so another host can trust one without replaying.
- **Level 4**: the request digest gives the captured response, with a freshness rule. #10405 §10 names the trap: once a fetched value is stored, it stands in for future calls until it is refreshed. A capture therefore needs a declared lifetime, after which the app is honestly impure again.
- **Level 5**: one key per phase, chaining the level-0 or level-1 key of the pure core run in that phase.

## Gatherer pipelines and the capture format

A gatherer is an impure shell that collects inputs, then runs a pure core on them, and repeats. The journal already records this shape for one world, because each gathered value is journaled as a `System` entry once the program has accepted it. What a multi-app pipeline lacks is a record that names the pure core. Inferred proposal: a phase record holding the phase number, the core's artifact and interface hashes, the content IDs of its inputs, the request digests and captured responses of its fetches, and the content IDs of its outputs. A run is then replayable if every phase record is present. Each pure core is cacheable on its own key, and the shell's impurity is confined to the gathering steps that the records show.

## Embed, reuse, remix and transpose

The journal's provenance already covers reuse and remix within one host. A fork records its parent and fork point. A bundle install records identity, ABI, lineage and signature, and pins or tracks later versions (`InstallPolicy`). Transposing an app to another platform or host needs the level to travel with it. [`BundleManifest`][bundle] carries author, name, version, content hash, ABI, lineage, licence, description and categories, but no capability requirements and no level. A receiving host cannot tell, before install, whether the bundle fetches, gathers or stays pure. Track D's specialization declarations are the natural place for the platform half of that contract.

## Reflection: what a routine user would want next

- **After 3 months**: authors want the platform to tell them their app's level from the code, and to refuse a declared level that the scan contradicts.
- **After 1 year**: users want to know, before opening a world, whether it reaches outside itself, and to see the embedded widgets that do.
- **After 2 years**: operators want to re-run any pure or derived component on any host and accept the result on its content hash, and to replay a fetching app from its captures when the source is gone.
- **After 5 years**: whole pipelines of gatherers and pure cores are audited by replaying their phase records, and an app's level is as ordinary a fact as its licence.

## Ideas for the inventory

Appended to [`idea-inventory.toml`](idea-inventory.toml) as IDEA-0468 to IDEA-0475. IDEA-0451 (the taxonomy) points here.

| ID        | Idea                                                                                                                                               |
| --------- | -------------------------------------------------------------------------------------------------------------------------------------------------- |
| IDEA-0468 | Define an app's level as the set of input classes a fresh re-run needs, ranked for display; composition by integrate is the union.                 |
| IDEA-0469 | Report an embedding host's level as a vector of its own level and one per slot, never folded into the host's contract.                             |
| IDEA-0470 | Add a source attribute (world-local, client device, external, other app) to each capability's purity class, so a level follows from it.            |
| IDEA-0471 | Declare the level in the world and bundle manifests, and refuse a declaration that omits any input class the used-capability scan derives.         |
| IDEA-0472 | Pin Wasm determinism in the sandbox engine (NaN canonicalization, deterministic relaxed SIMD) and test replay equality across engines.             |
| IDEA-0473 | An app-declared source set for `http.fetch`, intersected with the operator allowlist, with each capture's lifetime stated.                         |
| IDEA-0474 | A memo cache for level-0 calls keyed by artifact, interface, prior-state and input hashes, reusing the compile cache's scopes and re-verification. |
| IDEA-0475 | A phase record for gatherer pipelines that names each phase's pure core and the content IDs of its inputs, captures and outputs.                   |

## Candidate issues

Checked against open issues on 2026-12-03; none covers an app-level declaration, Wasm determinism options or a pure-call memo cache. #10405 §10 (transitive capability purity) is the design these extend.

1. [#18744](https://github.com/developing-today/code/issues/18744): **declare an app's purity level and check it against the used-capability scan** (IDEA-0471, with IDEA-0468 to IDEA-0470 as its definition).
2. [#18745](https://github.com/developing-today/code/issues/18745): **pin Wasm determinism options in the sandbox engine and test replay equality** (IDEA-0472).
3. [#18746](https://github.com/developing-today/code/issues/18746): **an app-declared source set for `http.fetch`** (IDEA-0473).
4. [#18747](https://github.com/developing-today/code/issues/18747): **memoise pure function calls** (IDEA-0474), after #18744.
5. The phase record (IDEA-0475) stays an inventory entry until Track F's app kinds name a first gatherer to build it for.

[purity]: https://github.com/developing-today/code/blob/feef64b0b809099735e88ee10e810540ec6e65ba/pkgs/id/crates/id-caps/src/world_caps/purity.rs
[platform]: https://github.com/developing-today/code/blob/feef64b0b809099735e88ee10e810540ec6e65ba/pkgs/id/examples/roc-world/platform.roc
[libman]: https://github.com/developing-today/code/blob/feef64b0b809099735e88ee10e810540ec6e65ba/pkgs/id/crates/id-caps/src/library_manifest.rs#L300-L316
[usedcaps]: https://github.com/developing-today/code/blob/feef64b0b809099735e88ee10e810540ec6e65ba/pkgs/id/crates/id-caps/src/used_caps.rs
[compose]: https://github.com/developing-today/code/blob/feef64b0b809099735e88ee10e810540ec6e65ba/pkgs/id/crates/id-caps/src/composition_purity.rs
[layoutcaps]: https://github.com/developing-today/code/blob/feef64b0b809099735e88ee10e810540ec6e65ba/pkgs/id/crates/id-web/src/default_home_routes/layout_caps.rs
[journal]: https://github.com/developing-today/code/blob/feef64b0b809099735e88ee10e810540ec6e65ba/pkgs/id/crates/id-worlds/src/world/journal.rs#L199-L290
[delivery]: https://github.com/developing-today/code/blob/feef64b0b809099735e88ee10e810540ec6e65ba/pkgs/id/crates/id-worlds/src/world/actor/execution/delivery.rs#L76-L165
[readonly]: https://github.com/developing-today/code/blob/feef64b0b809099735e88ee10e810540ec6e65ba/pkgs/id/crates/id-worlds/src/world/actor/execution.rs#L38-L66
[replica]: https://github.com/developing-today/code/blob/feef64b0b809099735e88ee10e810540ec6e65ba/pkgs/id/crates/id-worlds/src/world/replica.rs#L1-L25
[cache]: https://github.com/developing-today/code/blob/feef64b0b809099735e88ee10e810540ec6e65ba/pkgs/id/crates/id-worlds/src/world_cache.rs
[provenance]: https://github.com/developing-today/code/blob/feef64b0b809099735e88ee10e810540ec6e65ba/pkgs/id/crates/id-worlds/src/world/mod.rs#L374-L499
[sandbox]: https://github.com/developing-today/code/blob/feef64b0b809099735e88ee10e810540ec6e65ba/pkgs/id/crates/id-worlds/src/sandbox.rs#L136-L166
[bundle]: https://github.com/developing-today/code/blob/feef64b0b809099735e88ee10e810540ec6e65ba/pkgs/id/crates/id-worlds/src/program_bundle.rs#L133-L160
[fnhost]: https://github.com/developing-today/code/blob/feef64b0b809099735e88ee10e810540ec6e65ba/pkgs/id/crates/id-worlds/src/world_function_host.rs#L1-L40
