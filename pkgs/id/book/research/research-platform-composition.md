# Platforms: components, specializations, and capability composition

_Track D of the ID research fan-out ([#18437](https://github.com/developing-today/code/issues/18437)), written 2026-12-03 against `main` at `f85a41c42d`. The commissioning prompt is [`doc/2026-12-02T18-50-08Z_design_id-research-fanout-prompt/PROMPT.md`](https://github.com/developing-today/code/blob/main/doc/2026-12-02T18-50-08Z_design_id-research-fanout-prompt/PROMPT.md). Code observations name files under `pkgs/id/` and were read at that revision; nothing here was built or run. Where a statement is a design proposal rather than a reading of the code or a cited source, it says so._

_Companion chapter: `research-platforms.md` (also Track D) covers the declaration artefact and the pre-flight template; this chapter covers the component catalogue, the requirement-expression design, composition, the Kitty/companion platform, and the conformance kit._

> **Status update (2026-12-06, Phase 4):** Foundational Rust library contracts for §2–§5 and §8 landed in Phase 4 (`#18437`): `pkgs/id/crates/id-caps/src/cap_expr.rs` (`IDEA-0446` / `IDEA-0534`), `pkgs/id/crates/id-caps/src/preflight.rs` (`preflight_with_expr`), `pkgs/id/crates/id-caps/src/specialization.rs` (`IDEA-0447` / `IDEA-0533`), `pkgs/id/crates/id-caps/src/composition_purity.rs` (`WorldPurityVector`, `evaluate_dual_vector`, `EmbedBreach`), `pkgs/id/crates/id-caps/src/conformance_kit.rs` (`IDEA-0452` / `IDEA-0529` / `IDEA-0539`), and `pkgs/id/crates/id-caps/tests/platform_conformance_kit.rs` (see [Platform development: declarations and pre-flight](../development/platform-development.md)). Client/server pre-flight wire negotiation (`SessionCapabilityAgreement` handshake), runtime `id serve` enforcement, `semantic/2` lowerers, `id-companion/1` processes, and ECS projection benchmarks remain follow-up work.
>
> **Status update (2026-12-25, #32083):** Fantasy-console and retro-hardware targets under `pkgs/id/platforms/fantasy-console/` are classified as **cartridge machine profiles** (`kind = "cartridge-machine"`, `roc_app_platform = false`), not ID/Roc app execution platforms. Promotion to an ID/Roc app platform requires passing `#21467` (`id-platform-conformance`) over a measured majority of ordinary eligible catalog apps.
>
> **Status update (2026-12-31, `main` at `88ac4a7d`):** Three items listed as follow-up in the 2026-12-06 note above now have landed Rust library implementations on `main`: (1) `SessionCapabilityAgreement`, `PreflightRefusal`, and `SessionCapInspection` (`IDEA-0583` / `IDEA-0651`) in [`pkgs/id/crates/id-caps/src/cap_agreement.rs`](../../crates/id-caps/src/cap_agreement.rs) (wired with `preflight.rs`, `conformance_kit.rs`, and `session_synth/synth.rs`); (2) `semantic/2` component kinds (`meter`, `badge`, `toast`, `sparkline`, `tree`/`tree-item`) and deterministic degradation into `semantic/1` (`#21537`) in [`pkgs/id/crates/id-render/src/semantic_v2.rs`](../../crates/id-render/src/semantic_v2.rs) and `lower_semantic.rs`; and (3) Kitty graphics fast-path encodings (`t=s` POSIX shared-memory `ShmTransfer`, `#21541`, `IDEA-0584`) in [`pkgs/id/crates/id-worlds/src/kitty_fastpath.rs`](../../crates/id-worlds/src/kitty_fastpath.rs). Runtime `id serve` enforcement wiring, full `id-companion/1` companion processes, and ECS projection benchmarks remain follow-up work.

## The answer first

A platform in ID is not a port. It is a **declared, composable bundle**: a component vocabulary it can render, a capability set it can grant, and a set of specializations it honestly admits are not portable. The research converges on five claims:

- **Translatability is a per-component property with a named degradation, never a boolean.** Text, buttons, grids and forms translate everywhere ID runs today (HTML, Gemini, Gopher, TUI, native shell, web). Images, canvases and real-time input do not — and the honest answer is a _specified fallback_ (alt text, a turn-based reduction, a static frame), not silence. The catalogue in §1 grades every component kind ID already renders and names what each platform owes it.
- **ID has already invented the specialization declaration twice, in miniature.** The `http.fetch` source set (#18746: a world declares the hosts it may fetch, intersected with the operator allowlist, disclosed on the grant notice) and the purity level (#18744: a bundle declares the input classes it needs, checked against the used-capability scan) are the same shape: _declare → intersect with policy → check against the scan → disclose before grant_. Track D's job is to name that shape once, as the general platform-declaration format, before a third and fourth incompatible instance appear.
- **Capability requirements need to be expressions, not lists.** Required vs optional, all-of vs any-of, and preference-ordered alternatives ("a canvas, else a grid, else text") are all already implicit in how apps degrade across ID's shells; they are just not sayable. §3 designs the expression form, deliberately small: a list of clauses, each clause a preference-ordered set of capability terms, the whole expression in conjunctive form so evaluation is a fold and a refusal can name the exact clause that failed.
- **Composition is the platform constructor, and the purity algebra is its precedent.** `crates/id-caps/src/composition_purity.rs` already composes platforms two ways — embed (a vector: the host's level plus one per slot) and integrate (a union). The same two verbs are the right constructors for capability sets: a platform assembled for a world must hand the app _exactly_ the intersection the declarations produce — no ambient extras — and the server must be able to generate that combination mechanically from the declaration (§4).
- **The Kitty-plus-companion platform is the first platform that is two processes, and ID already has its seed.** `id-bevy-bridge` and `id-bevy-presenter` split a heavy engine from its presenter today. §6 designs the general form: a thin terminal speaking the Kitty graphics protocol at 120 fps class rates, a companion process holding the simulation and any arbitrary-code work, a narrow capability-mediated protocol between them, and a trust boundary that keeps the terminal itself free of arbitrary local access.

What to avoid, consistently across the prior art: capability systems where the effective set cannot be inspected before running (the ambient-authority failure the used-capability scan exists to kill), specialization that is invisible to the person connecting (the prompt's rule: a user must always know whether everyone in a world is running the same code), and performance claims without a measurement plan (§7 attaches one to every claim).

## 1. Component translatability

ID's render path today is split across `id-render`, the platform crates `id-platform-html`, `id-platform-gemini` and `id-platform-gopher`, and the shells `id-web`, `id-tui-shell`, `id-native-shell`, `id-hw-shell` and `id-android-remote`. The component vocabulary an app can emit is therefore already implicitly graded by which of those surfaces can express it. Making the grading explicit — one row per component kind, one column per platform family, and a named degradation per cell that cannot be honoured — is the catalogue this track owes. The shape of the catalogue (proposal):

| Component       | Semantics           | HTML/web | Native shell            | TUI              | Gemini/Gopher                         | Degradation rule                    |
| --------------- | ------------------- | -------- | ----------------------- | ---------------- | ------------------------------------- | ----------------------------------- |
| text / heading  | ordered prose       | native   | native                  | native           | native                                | none needed                         |
| button / link   | one named action    | native   | native                  | native           | native (link only)                    | action list on action-less surfaces |
| form fields     | named, typed input  | native   | native                  | native           | input prompt (Gemini) / none (Gopher) | one-field-at-a-time wizard          |
| grid / table    | row×column data     | native   | native                  | native           | preformatted block                    | paged rows                          |
| image           | a referenced blob   | native   | native                  | Kitty/sixel only | link to the blob                      | alt text + blob link                |
| canvas / scene  | positioned drawing  | native   | native (scene plugins)  | Kitty frames     | static frame render                   | last-frame snapshot + caption       |
| audio cue       | a named sound       | native   | native (scheduled cues) | bell/none        | none                                  | visual cue substitution             |
| real-time input | continuous controls | native   | native                  | key events       | none                                  | turn-based reduction, declared      |

Two rules fall out of the table. First, **a degradation is part of the component's contract, not the platform's improvisation**: the app (or the component library on its behalf) states what "this, but less" means, so two platforms degrade the same world the same way. Second, **new component kinds should be admitted by their degradation story**: a component that can name an honest fallback for the text-only platforms is portable by construction; one that cannot is a specialization and must be declared as one (§2). The hardware shell's partial-display experiment recorded in `research-clients.md` (a 240×240 framebuffer strip-rendered in 240×20 bands) is the catalogue's extreme cell made real: even "an image" degrades to a _scheduled sequence of strips_ with its own completion contract, and the chapter correctly refuses to call the arithmetic a successful run.

Prior art worth stealing from: the Web's own content negotiation and `<picture>`/srcset lineage (the client advertises, the server selects, the fallback is in the markup), and WASM-4/TIC-80's fixed tiny surface (Track F's fantasy consoles), which prove a _closed_ component vocabulary is a feature for authors: everything in it translates because nothing else is sayable.

## 2. Specializations, honestly declared

A specialization is any behaviour a platform offers that the portable set does not: HTML components and CSS, raw HTTP behaviours, terminal-specific features (Kitty graphics, sixel, hyperlinks), Gemini idioms (client certificates as identity), a companion process's engine surface. The prompt's rule is absolute: **specializations are visible and queryable by clients before connecting**, and the client UX must answer "does this world act differently on my platform?" before the session starts, not after.

ID's two existing instances define the pattern to generalise:

- **Declared fetch sources (#18746).** A world manifest declares a fetch source set (host/port entries, each with an optional capture lifetime); a fetch is admitted only if the host is in _both_ the declared set and the operator allowlist, with distinct stable reason codes for "undeclared" vs "not allowed"; the declared set is disclosed on the capability grant notice. (First slice landed via PR #18775; disclosure via PR #18812.) Each successful fetch journals a metadata-only capture record — URL, capture time, and the lifetime in force — under journal version 23 (#18993), and the declared lifetime is enforced at capture use (#18888): a capture stands as the world's record of the fetched value for its lifetime and each successful fetch renews it, but a fetch of a URL whose latest standing capture is past `captured_at + lifetime` at the world clock is refused with a third distinct code, `http_fetch_capture_expired`. A source with no declared lifetime never expires. Re-declaring the source set retires the standing captures recorded under the old declaration, which is the recovery path: re-declare, and the URL may be fetched and captured afresh.
- **Declared purity level (#18744).** A bundle may declare a level; install refuses a declaration whose input classes do not cover every class the used-capability scan derives, with a stable reason code — and equal display ranks are explicitly not enough, the _class sets_ must cover. (Derivation landed via PR #18788.)

The general declaration format (proposal) is therefore one manifest section with three fields per entry: the **term** (a capability, component or behaviour name from the registry), the **scope** (which platforms it applies to, or `only:` a named platform), and the **disclosure text** the client shows verbatim. The query mechanism is the pre-flight of §5: the declaration is part of the world's published manifest, fetchable without joining, and diffable — a client can answer "what changes if I connect over Gemini instead of web?" by evaluating the same manifest against two platform profiles. A specialization that is not in the manifest does not exist as far as the platform is concerned: the host must not grant it, which is the fetch-source rule ("undeclared host is refused") generalised to behaviour.

## 3. Capability requirements as expressions

Worlds and apps declare what they need; platforms declare what they can grant; the session runs on the evaluated result. The expression language must be small enough to evaluate by fold and to explain in one sentence per refusal. Proposal:

- A **term** is a capability name with optional parameters (`http.fetch`, `fs.read(scope=world)`, `component.canvas`).
- A **clause** is a preference-ordered list of terms: the first the platform can satisfy is taken ("canvas, else grid, else text-only").
- A **requirement** is a set of clauses, all of which must be satisfied (conjunctive form), each clause marked **required** or **optional**; an unsatisfied optional clause degrades, an unsatisfied required clause refuses.
- Parameters compose by intersection, following #18746: a term is satisfied only if the requested parameters are inside both the platform's grantable set and the operator's policy.

This is deliberately weaker than a general constraint solver: no negation, no disjunction across clauses, no arithmetic. Every real case in the prompt — "requires HTTP, merely uses files", "file access isolated per user / per world / per world-user pair" (a parameter, not a new capability), "a terminal that additionally lets Roc apps curl a specific address set" (a platform whose grantable set is the terminal set plus one parameterised term) — is expressible, and evaluation stays a left fold whose trace _is_ the explanation. The used-capability scan closes the loop from the other side: requirements say what an app _asks_, the scan derives what it _uses_, and §2's coverage rule (declared classes must cover derived classes, per #18744) becomes the general admission check for any declared requirement.

## 4. Composition into custom platforms

If requirements are expressions, a platform is an _evaluated environment_: the set of granted terms a session actually runs with. Composition is then how platforms are built from other platforms, and `composition_purity.rs` already supplies the two constructors, today for purity levels:

- **Integrate = union.** Two platforms composed into one surface; the level (and, by extension, the granted set) is the union, and the disclosure is the union's disclosure.
- **Embed = vector.** A host platform embeds slots; the result is reported per-part — the host's own level plus one per slot — because the user is _in_ several platforms at once and each must be disclosed separately.

The server-side obligation from the prompt follows mechanically: given a world's requirement expression and the operator's policy, the platform **generates the exact capability combination** — evaluates the expression, intersects with policy, and hands the app precisely that set, journaled like the capability ceiling (the #18746 journaling rule) so a reader of the journal can reconstruct what any session could reach. Per-user, per-world and per-world-user isolation are scope parameters on the storage terms of that generated set, chosen by the operator, visible in the disclosure.

## 5. Client pre-flight

Pre-flight is the client-side evaluation of the same expression, run before connecting:

1. The client fetches the world's manifest (requirements, specializations, declared level) without joining.
2. It evaluates the requirement against its own platform profile and the user's local policy.
3. The outcome is one of: **start** (with the agreed set, inspectable by both sides), **start degraded** (the optional clauses that failed, named, with their §1 degradations), or **refuse** (the required clauses that failed, named — an explainable refusal, never a bare error).

The design constraint that makes this trustworthy is symmetry: client and server run the _same_ evaluator over the _same_ manifest, so a pre-flight "yes" cannot become a server-side "no" for a different reason. Dry-run negotiation and introspection APIs (the prompt's platform-development method) are this same evaluation exposed as a tool: `what would I get, what would I lose, and why` — for authors as much as for clients.

## 6. The Kitty + companion-process platform

The high-performance terminal path is the prompt's concrete new platform, and it generalises a split ID already has: `id-bevy-bridge` / `id-bevy-presenter` separate a Bevy engine from the surface that presents it. The design (proposal, building on that precedent):

- **The terminal** is thin and capability-poor by design: it speaks the Kitty graphics protocol (image placement at terminal frame rates — the 120 fps class the prompt names), forwards input, and holds no arbitrary local access. Its platform profile is small, fixed and auditable.
- **The companion** is a platform process in a server role — on the user's machine or remote — that holds the simulation and does the heavy or arbitrary work (a game engine, a native library, a DLL). It talks to the world host as a platform in its own right, with its own declared capability set.
- **The protocol between them** carries frames one way and input the other, over a channel whose contents are exactly: rendered frames (blobs), input events, and the session's capability disclosures. The companion never receives terminal-local authority; the terminal never receives companion code. When the companion is remote, the same protocol runs over the session's existing transport and the _latency budget becomes a declared property of the platform profile_ (Track E's latency honesty), so an app can refuse or degrade knowingly.
- **Trust boundary:** the companion is where arbitrary code lives, so it is the thing the capability system must describe most precisely — its grants are a generated set per §4, and its failure or compromise degrades to "the terminal shows the last frame and the refusal", not to local access.

This split is also a scale story: the companion does simulation; the terminal just renders — the Habitat lesson (Track A) that operators need in-world tools, restated as an architecture.

## 7. Performance architecture, with measurement plans

ECS (entity-component-system) is the natural execution model for very large simulations — data-oriented iteration over component arrays is how Bevy (already in-tree via the bridge) and its lineage (EnTT, Flecs) reach their numbers — and the honest research output is not "use ECS" but the boundary: **the world graph is the durable truth; an ECS is a per-session, rebuildable projection of the subgraph a simulation touches.** Interest management (who needs which entities at what rate) is then a query over the graph, replication rates are per-interest-set, and the graph layer's obligation is to serve projection deltas without becoming the bottleneck — the same shape as Track C's live queries, consumed at simulation rates.

Benchmarks or it didn't happen — every claim above carries its measurement plan:

- **Projection cost:** time to build and incrementally update an ECS projection for a 10k-entity world subgraph under a recorded journal; pass bar set against the existing world_bench harness family (#18619's measured per-carrier baselines are the transport half of this rig).
- **Frame path:** Kitty-protocol frame delivery from companion to terminal at a sustained rate, measured end-to-end (not inferred from protocol ceilings — the `research-clients.md` rule).
- **Pre-flight cost:** manifest evaluation time as a function of expression size; it must stay trivially cheap (it runs on every connect), and the test is a fuzzed expression corpus, not a single example.

## 8. Conformance and the platform-development method

A platform is a promise; the conformance kit is how a new platform proves it keeps the promise. The kit (proposal) is a fixed corpus of checks any platform must pass, in the three families the prompt names:

- **Capability honesty:** every granted term in a generated set is exactly the evaluated expression ∩ policy — tested by evaluating a corpus of expressions and diffing the granted set, including the refusal cases and their reason codes.
- **Component semantics:** every component in the platform's declared vocabulary renders with its §1 degradation on a golden corpus — the starter-library apps of Track F are this corpus in disguise (a platform that cannot host a good chess and a good solitaire with the same component set is missing something).
- **Journal contract:** a session's events replay to the same world state — the Track G determinism property, checked per platform, including the embedded (vector) case.

The method that follows: build a platform at one capability level at a time, declare before you implement (the manifest is the first artifact, not the last), and let the kit's corpus — not the platform author's own examples — be the evidence.

## Reflection: what a routine user expects

- **3 months:** the pre-flight answer is never wrong — "you can't run this world, and here is the exact missing piece" is trusted because it has never lied; degraded starts say what they degraded.
- **1 year:** users choose platforms the way they choose shells today, and worlds advertise their specializations the way apps advertise permissions — a world's manifest is a thing users actually read.
- **2 years:** third-party platforms (such as a Kitty/companion platform not built by the core team, or any future target that clears `#21467` `id-platform-conformance` over ordinary catalog apps) earn trust through the conformance kit rather than reputation, while fixed-capability cartridge machines remain honestly labeled as cartridge machine runtimes (`#32083`).
- **5 years:** the declaration format is the boring, stable centre: components and capabilities have been added for years without a format break, because the expression language was kept too small to need one.

## Sources

- The fan-out prompt, Track D and the standing rules quoted in it: `doc/2026-12-02T18-50-08Z_design_id-research-fanout-prompt/PROMPT.md`.
- In-tree state read at `f85a41c42d`: platform crates `id-platform-html`, `id-platform-gemini`, `id-platform-gopher`; shells `id-web`, `id-tui-shell`, `id-native-shell`, `id-hw-shell`, `id-android-remote`; `id-bevy-bridge`, `id-bevy-presenter`; `crates/id-caps/src/composition_purity.rs` and `crates/id-caps/src/world_caps/purity.rs`.
- Landed precedents: #18746 fetch-source declarations (PR #18775; disclosure PR #18812), #18744 purity levels (PR #18788).
- Sibling chapters: `research-clients.md` (shells and the partial-display measurement rule), `research-purity.md` (Track G), `research-transports.md` (Track E, latency honesty), `research-apps.md` (Track F, fantasy consoles — classified under `#32083` as fixed-capability cartridge machine profiles).
- External systems named: Kitty graphics protocol (kovidgoyal/kitty), Bevy ECS, EnTT, Flecs, WASM-4, TIC-80, Croquet (via Track A).

## Canonical living specifications and CI

- **Wants and capability protocol:** [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md) is the normative specification for guest capability `wants` declarations, ceilings, and provider contracts enforced by the world runtime.
- **Plaza Host ABI v1:** [`ABI.md`](../../examples/roc-world/ABI.md) defines the Roc guest/host ABI boundary between compiled world modules and the `id-worlds` host (`16` `plaza_*` exports plus linear `memory`, `plaza_abi_version() -> 1`, and paired startup getters `plaza_compiler_dialect_version() -> 1` for `roc-v1` and `plaza_state_codec_version() -> 1` for `utf8-text-v1`).
- **Web Wasm ABI v1 & native stdio platform:** [`roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md) specifies the browser Wasm contract (`14` `web_*` exports plus linear `memory`, `web_abi_version() -> 1`, `12` required plus `2` optional diagnostic exports `web_error_ptr`/`web_error_len`), while [`roc-stdio/platform.roc`](../../examples/roc-stdio/platform.roc) defines the native `x64musl` 3-callback stdio platform (`roc_init`, `roc_update`, `roc_view`).
- **CI & schedule registry:** [`doc/fleet-schedule-registry.md`](../../../../doc/fleet-schedule-registry.md) tracks the scheduled check inventory, including [`.github/workflows/id-check.yml`](../../../../.github/workflows/id-check.yml) (daily at `41 8 * * *` UTC plus `workflow_dispatch`, with `5`-`60` minute per-job timeouts) and [`.github/workflows/id-roc-game.yml`](../../../../.github/workflows/id-roc-game.yml) (daily at `17 7 * * *` UTC plus `workflow_dispatch`).
- **Patch-series exchange:** [`doc/living/patch-series-exchange.md`](../../../../doc/living/patch-series-exchange.md) governs how doc and code patch series are produced, audited, and exchanged.
