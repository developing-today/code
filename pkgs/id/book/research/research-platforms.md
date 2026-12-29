# Platforms: declarations, translatability, and pre-flight

_Track D of the ID research fan-out ([#18437](https://github.com/developing-today/code/issues/18437)), written 2026-12-03 against `main` at `f85a41c42d`. The commissioning prompt is [`doc/2026-12-02T18-50-08Z_design_id-research-fanout-prompt/PROMPT.md`](https://github.com/developing-today/code/blob/main/doc/2026-12-02T18-50-08Z_design_id-research-fanout-prompt/PROMPT.md). Code observations name files under `pkgs/id/` and were read at that revision; nothing here was built or run. Where a statement is an inference rather than a reading, it says so._

> **Status update (2026-12-06, Phase 4):** After this snapshot, `platform_declaration.rs` (#18876) and `preflight.rs` (#18877) landed upstream, and Phase 4 (`#18437`) landed the foundational `id-caps` library contracts in [`cap_expr.rs`](../../crates/id-caps/src/cap_expr.rs) (`IDEA-0446` / `IDEA-0534`), [`preflight.rs`](../../crates/id-caps/src/preflight.rs) (`preflight_with_expr`), [`specialization.rs`](../../crates/id-caps/src/specialization.rs) (`IDEA-0447` / `IDEA-0533`), [`conformance_kit.rs`](../../crates/id-caps/src/conformance_kit.rs) (`IDEA-0452` / `IDEA-0529` / `IDEA-0539`), and [`platform_conformance_kit.rs`](../../crates/id-caps/tests/platform_conformance_kit.rs) (documented in [Platform development: declarations and pre-flight](../development/platform-development.md)). Runtime `id serve` admission wiring, client pre-flight wire endpoints, `AppManifest` (`app.toml`) promotion, Kitty+companion runtime processes, and ECS performance declarations remain follow-up work.
>
> **Status update (2026-12-25, #32083):** The historical 2026-12-03 remarks below about treating Track F fantasy consoles as ID platform declarations are superseded by `#32083`. The declarations under [`pkgs/id/platforms/fantasy-console/`](../../platforms/fantasy-console/README.md) are classified as **cartridge machine profiles** (`kind = "cartridge-machine"`, `roc_app_platform = false`), not ID/Roc app execution platforms (which run [Plaza ABI v1](../../examples/roc-world/ABI.md) guests). Actual ID/Roc platform promotion is gated solely by `#21467` (`id-platform-conformance` / [`platform_conformance_kit.rs`](../../crates/id-caps/tests/platform_conformance_kit.rs) and [`platform_conformance_shortfall.py`](../../../../scripts/platform_conformance_shortfall.py)) over a measured majority of ordinary eligible catalog apps.

## The answer first

A platform, in ID, should be **a declaration before it is a runtime**. The tree already contains the declaration machinery — signed provider manifests, a static capability scan, a composition algebra, per-platform crates for Gemini, Gopher and HTML — but the pieces describe _providers and apps_, and no artefact yet describes _a platform_ as one signed, versioned declaration an app can check before it runs. Three positions:

- **Declared specializations are the translatability mechanism.** A component translates between platforms exactly when both platforms declare the components they provide and the capability expressions they satisfy; the used-capability scan (#10923) already derives what an app actually reaches. Translatability is therefore a _comparison of two declarations and one scan_, not a porting project. Where the comparison fails, it fails by naming the missing capability — which is the only honest failure mode.
- **Pre-flight is a pure function of declarations.** Given an app's declared requirements, its scanned used set, and a platform's declaration, "will this app run here, and what will it lose?" is decidable without executing anything. ID has every input: `library_manifest.rs` already computes structural purity from declared requirements; `declaration.rs` already gives providers a signed, versioned, forward-only declaration format. The missing artefact is the platform declaration that pre-flight reads, in that same format family.
- **Conformance kits are fixtures, not test suites.** The record-store port earned its profiles by passing a shared 25-step fixture with a reference model. Platforms should be admitted the same way: a platform declaration ships with the fixture results that prove it, and a kit is a fixture corpus plus an oracle, reusable by platforms ID has not met yet — the fantasy consoles of Track F were originally proposed as the cheapest first declaration examinees _(superseded by `#32083`: they are `cartridge-machine` profiles, while ID/Roc platform admission uses `#21467` `id-platform-conformance` over ordinary catalog apps)_.

What already exists and can carry this:

- **A provider declaration model, implemented**: one signed manifest per (provider identity, instance) is the sole declaration artefact; format version 1 is ed25519 over a canonical encoding; the compile-time catalogue is the degenerate case projected into the same shape, so built-in and runtime-filed providers are indistinguishable downstream of admission (`id-caps/src/declaration.rs`, #5898/#8362).
- **Capability-requirement expressions in embryo**: library manifests declare platform requirements and structural purity is computed from them; the used-capability scan derives the _actual_ requirement set from source and can certify purity.
- **A composition algebra**: embed (containment) and integrate (union) with evaluated purity profiles and a refused direct-IPC boundary (`composition_purity.rs`).
- **Real platform crates**: `id-platform-gemini`, `id-platform-gopher`, `id-platform-html` — three small platforms whose differences are exactly what a declaration must express.
- **A terminal platform with a companion process in production shape**: the Kitty graphics pipeline (`kitty_still.rs`, `kitty_graphics`) renders stills through the terminal protocol — a platform whose "components" are a terminal, an image protocol, and a host process.
- **A conformance culture**: `tests/conformance.rs`, `tests/port_contract.rs` and the `port-v1.json` fixture prove ID already admits surfaces by fixture.

What is missing:

- A platform declaration artefact (the provider format generalised from provider to platform).
- A requirement-expression language shared by apps and platforms (today: library manifests have one shape, provider manifests another).
- A pre-flight checker that consumes declarations + scan and answers run / run-degraded / refuse, with named missing capabilities.
- An ECS-shaped performance statement: which platform shapes are entity-component workloads (swarms, games, simulations) and what the declaration must promise about iteration cost.
- A conformance kit for platforms, as a fixture corpus distinct from the store port's kit.

## What exists today

### Providers declare; platforms do not

The provider declaration model is the most complete declaration system in the tree: signed manifests, signature verification at admission and on every change, forward-only version/epoch enforcement, a lifecycle, and a discovery view. Its own header is explicit about its scope — providers — and about its two deliberately unanswered questions (key rotation is a new identity; federation-scope admission is routed to a parent). A platform today is instead a _crate_: `id-platform-gemini` and `id-platform-gopher` are each a single `lib.rs`; the platform's contract is its code. That is fine for three platforms and untenable for thirty, and it is exactly the gap Track F's fantasy consoles expose: WASM-4's entire value as a first fixed-machine declaration is that its cartridge contract is small enough to write down completely _(under `#32083`, classified as a `cartridge-machine` declaration rather than an ID/Roc app execution platform; actual platform promotion requires `#21467` conformance)_.

### Requirements are computed twice, in two vocabularies

A library declares platform requirements and `is_structurally_pure` is computed over them; a Roc world's reachable capability names are scanned from source, over-approximating on purpose, with computed names recorded as `<unknown>` and the certified bit cleared. These are the declared and the derived views of the same fact, and the purity chapter (Track G) already showed they are never yet compared for an _app_. For platforms the comparison is the product: declared requirement (what the author claims), scanned requirement (what the code reaches), platform declaration (what the host offers) — pre-flight is the three-way diff, and every disagreement among the three is a named finding, not a runtime surprise (IDEA-0525).

### Composition is an algebra with two operations

Embed and integrate are defined, evaluated, and exposed over HTTP for the layout demo; a wildcard grant can never look pure; a direct call across an embed boundary is refused as an isolation violation. What the algebra does not yet have is a _platform_ operand: composing two apps is defined, composing an app with a platform's declared specializations is not. The specialization case matters because it is the common one — an app that uses a platform's accelerator (a Kitty stills pipeline, an HTML canvas) when present and degrades when absent is integrating with a _declared optional component_, and the declaration is where "optional" must live (IDEA-0526).

### The Kitty platform is the worked example nobody wrote down

The Kitty-terminal platform is ID's strangest and most instructive: the terminal is the display server, the graphics protocol carries stills, and a companion host process does the conversion work (`kitty_still.rs` is explicitly "the front half" of that pipeline). Its contract — terminal capability probes, image placement semantics, a companion process lifecycle — exists only as code and issue history (#13623). As a declaration it would be the template for every future "platform = host program + protocol + companion process" shape, which is the shape of most real platforms ID will meet (editor hosts, chat clients, game engines). Writing it down is IDEA-0527.

### ECS is a workload claim, not an architecture to adopt wholesale

The swarm and game surfaces (id-bevy-bridge, id-bevy-presenter) already import an ECS engine's vocabulary. The research conclusion is narrow: ECS matters to this track as a _performance declaration_ — a platform that hosts entity-component workloads must state its iteration and query costs the way a store profile states durability (Track B), because "runs the app" and "runs the app at frame rate" are different pre-flight answers. Bevy's own discipline (systems declare their component access, the scheduler checks conflicts statically) is the prior art for requirement expressions at the component level, and it rhymes with the used-capability scan: derive the access set, compare it with the declaration, refuse the mismatch before runtime (IDEA-0528).

## The prior art, one by one

### WebAssembly component model and WIT

The component model's interface types (WIT) are the industry's current answer to declared specializations: worlds declare imports and exports, adapters are generated where shapes almost match, and composition is a linking operation over declarations. **Steal:** the world/import/export vocabulary for the platform declaration — an ID platform declaration should read as "this world provides these components, requires these host capabilities". **Avoid:** the toolchain gravity; ID's declaration format already exists in the provider model and should be generalised, not replaced by a WIT pipeline.

### Android manifests and iOS entitlements

The two deployed-at-scale requirement-expression systems: an app declares permissions and features (`uses-feature`, required or optional), the platform declares what it has, and the store performs pre-flight at install time — including the degraded case ("this device lacks the optional feature; the app still installs"). **Steal:** the required/optional distinction as a first-class bit on every requirement, and install-time (admission-time) pre-flight as the user-visible moment. **Avoid:** permission-as-consent-theatre; ID's grant flow (Track G / #18746) already treats disclosure as an operator act, and pre-flight findings should feed that disclosure, not a click-through.

### Language servers and editor platforms

VS Code's extension host is the companion-process platform at scale: extensions declare activation events and contributed points, the host is a separate process, and capability negotiation happens at activation. **Steal:** activation events as declared laziness — a platform need not start a companion process for an app that never reaches the capability that needs it, which the used-capability scan can prove statically. **Avoid:** an API surface that grows by accretion with no declaration version discipline; ID's forward-only epoch enforcement is the better default and already implemented for providers.

### Conformance kits: TCKs and the port fixture

Java's TCKs and the WHATWG test suites share the shape ID's port fixture already has: a corpus, a reference expectation, and a rule that passing is the admission ticket. The store port's 25-step fixture is the local proof this culture works here. **Steal:** nothing external — generalise the local pattern. A platform conformance kit (IDEA-0529) is a fixture corpus over declarations: given this app declaration + scan and this platform declaration, the pre-flight answer must be exactly this, including the named missing capabilities. Platforms then self-certify by publishing kit results beside their declaration, the way store profiles publish fixture results.

## The declaration that is missing

One artefact joins the track: a **platform declaration** (IDEA-0524) — signed, versioned, forward-only, in the provider format family — naming the platform's components, the capability expressions it satisfies, its optional specializations, its companion processes and their lifecycles, and its performance class for ECS-shaped workloads. With it, pre-flight is a checker; without it, every new platform is a porting negotiation. The reflection: at 3 months a user wants an app to say _before_ install what it will lose on their terminal; at 1 year, a platform author wants to publish a declaration and a kit result instead of courting app authors; at 2 years, a specialization (a new console, a new chat host) should be adoptable by declaration alone; at 5 years, the declarations are the archaeology — they are how a future reader learns what a 2026 platform promised, which is why they are signed and versioned rather than wiki pages.

## Inventory entries added by this track

IDEA-0524 to IDEA-0529, appended to `idea-inventory.toml`: the platform declaration artefact (0524), three-way pre-flight — declared vs scanned vs offered (0525), declared optional specializations in the composition algebra (0526), the Kitty + companion-process platform written as the template declaration (0527), ECS workload performance classes in platform declarations (0528), and a platform conformance kit as a fixture corpus over declarations (0529). Numbering follows this lane's Track B (IDEA-0492–0499) and Track C (IDEA-0500–0505) entries and renumbers on rebase if a sibling track lands first, per the standing protocol.
