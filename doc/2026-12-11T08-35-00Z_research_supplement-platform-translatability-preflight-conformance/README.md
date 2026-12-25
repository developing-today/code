# Supplement — Component Translatability, Honest Platform Specializations, Capability-Requirement Expressions, Client Pre-Flight Negotiation, and Conformance Kits

- **Programme:** ID Research Fan-Out (`developing-today/code#18437`) — research-supplement workstream, tracked by `developing-today/code#21513` (under `developing-today/code#20785`)
- **Annotates:** Track D record, §1, §2, §3, §5, §8 (`IDEA-0446`, `IDEA-0447`, `#5854`, `#12921`) — [`doc/2026-12-02T19-30-00Z_research_track-d-platforms-components-caps-ecs/README.md`](../2026-12-02T19-30-00Z_research_track-d-platforms-components-caps-ecs/README.md)
- **Cells covered:** `D7`–`D9` (batch `21513-b8`)
- **Date (UTC):** `2026-12-11`
- **Method & citation discipline:** Every external claim cites a live-verified primary specification URL (all URLs in §7 verified HTTP 200 on `2026-12-11`). Inference is marked as inference. Strictly additive: edits no frozen track record, changes no inventory status, closes nothing.

## 1. Why this supplement exists

Track D defines ID's multi-platform portability spine: a 39-kind portable component translatability catalogue (§1), honest behavioral specialization declarations (`IDEA-0447`, §2), a formal capability-requirement expression language (`IDEA-0446`, §3), a 4-step client pre-flight negotiation handshake (§5), and a machine-runnable `id-platform-conformance` test kit (§8).

A term census of the frozen Track D record (`2026-12-11`) highlights three blind spots: `WASI` appears **0** times, `version negotiation` appears **0** times, and `downgrade` appears **0** times. Track D specifies ID's capability-world model from scratch without comparing it to the deployed **WebAssembly Component Model / WIT `world`** specification, and specifies client pre-flight without addressing **version-skew or silent capability-downgrade attacks** during negotiation.

## 2. WebAssembly Component Model & WIT Worlds — prior art for `IDEA-0446` and `IDEA-0447`

### History and purpose

The **WebAssembly Component Model** and **WASI 0.2** (sources S1–S3) define portable, language-agnostic software components using **WIT (Wasm Interface Type)** files. A WIT `world` explicitly lists every `import` (host capability required) and `export` (interface provided) with strongly typed records, variants, and resource handles — enforcing capability-based composition at link time (source S3).

### Extracted useful ideas and learnings

- **`world` imports/exports mirror ID's capability-requirement expressions.** Just as Track D §3's `app.toml` declares `requires` / `prefers` / `optional` capabilities (`IDEA-0446`), WIT worlds separate pure interface definitions from host-supplied resource handles so a component cannot ambiently reach the filesystem or network.
- **Explicit resource handles vs. stringly-typed capability names.** WIT treats capabilities as typed `resource` values with well-defined methods and drop semantics (source S3). Adopting typed capability schemas (rather than untyped string tags) in `IDEA-0446` makes scoped parameter narrowing (§3.3's zero-widening invariant) mechanically checkable by a static validator.

### Mistakes and failure modes

- **Combinatorial world explosion without profiles.** Early WASI experiments struggled when every host invented bespoke interface combinations. WASI 0.2 solved this by defining standardized **worlds** (`wasi:cli/command`, `wasi:http/proxy`) as conformance baselines (source S1). Track D §8.1's Capability Tiers (Levels 0–4) are ID's equivalent of WASI standard worlds — keeping the number of canonical baseline profiles small is essential so app authors do not face an N x M testing matrix.

## 3. Component translatability and semantic degradation — WAI-ARIA APG precedent

### History and purpose

The **W3C WAI-ARIA Authoring Practices Guide (APG)** (source S4) defines semantic UI patterns (dialog, treegrid, listbox, combobox, menu, tabs) by their **state model, roles, and keyboard interaction contract**, independent of visual pixels — enabling identical semantics across visual browsers, screen readers, and Braille displays.

### Learnings and failure modes

- **Semantic-first contracts survive radical rendering changes.** Track D §1's 39 portable component kinds (projected across Web, Native, TUI, Gemini, Gopher, and Hardware shells) succeed only when each component's **interaction contract** (focus, selection, submit, cancel, live-region updates) is specified independently of layout geometry, exactly as ARIA APG separates role/state from CSS.
- **The "ARIA div-soup" failure mode.** On the web, authors routinely override semantic roles with custom visual widgets that break keyboard and assistive-tech navigation. Track D §2's **honest platform specializations (`IDEA-0447`)** must prohibit silent behavioral drift: if a world uses a platform-specific specialization (e.g., Kitty graphics canvas or native haptic/gyro input), its `app.toml` MUST declare the severity tag (`cosmetic`, `degraded`, `divergent`, `unsupported`) and the fallback semantic component, verified by the conformance kit.

## 4. Client pre-flight negotiation — HTTP RFC 9110 lessons and downgrade protection

### Mechanism and deployed failure modes

Track D §5 specifies a 4-step pre-flight handshake returning either an agreed session capability set or a structured shortfall tree. HTTP content negotiation (**RFC 9110 §12**, source S5) is the longest-running deployed precedent for client-server capability negotiation — and its failure modes are well-documented:

- **Negotiation fingerprinting and combinatorial ambiguity.** Advertising every fine-grained client capability verbatim leaks device identity and creates ambiguous quality-factor (`q=`) tie-breaks (source S5). ID's pre-flight should advertise coarse **profile tiers + explicit opt-in extensions**, not raw hardware fingerprints.
- **Silent downgrade and version-skew attacks.** Track D has **0** occurrences of `downgrade` and **0** occurrences of `version negotiation`. If an intermediary strips an optional capability (e.g., E2EE/MLS or signed-journal verification) from a client's pre-flight offer, a naive server silently negotiates a weaker session. ID's agreed session capability set (§5.3) MUST be **transcript-bound** (signed/hashed over both the client's offered profile, the server's required/optional expression, and the schema version) so any mid-flight stripping or downgrade is detected before session start.

## 5. Machine-runnable conformance kits (`id-platform-conformance`)

### Learnings from JSON Schema 2020-12

**JSON Schema Draft 2020-12** (source S6) ships a language-independent, declarative test suite of `(schema, instance, valid)` vectors that every conforming implementation runs mechanically. Track D §8.2's `id-platform-conformance` should follow the same golden-vector architecture:

- **Three vector families per Capability Tier (Levels 0–4):** (1) **translatability vectors** (every portable component kind renders non-empty semantic output and handles canonical input events); (2) **shortfall/refusal vectors** (unsatisfied `requires` clauses MUST produce a deterministic shortfall tree, never silent partial launch); and (3) **downgrade-rejection vectors** (tampered pre-flight transcripts MUST fail closed).
- **Schema-validated transcripts.** Publishing a JSON Schema 2020-12 definition for `app.toml` capability expressions, shortfall trees, and conformance receipts lets non-Rust platforms (web, mobile, embedded) validate their outputs without linking Rust crates.

## 6. Extracted ideas — mapping to ID

| Precedent mechanism                                  | Track D counterpart                | Verdict for ID                                                                   |
| ---------------------------------------------------- | ---------------------------------- | -------------------------------------------------------------------------------- |
| WASI 0.2 standard `world` baselines & WIT `resource` | §3 (`IDEA-0446`) & §8.1 Tiers 0–4  | **Adapt** typed capability resources + small set of canonical baseline worlds    |
| WAI-ARIA APG role/state/keyboard contract            | §1 Component translatability       | **Steal** interaction-first semantic contracts independent of layout geometry    |
| RFC 9110 §12 content negotiation caveats             | §5 Client pre-flight handshake     | **Avoid** raw fingerprinting; use coarse profile tiers + explicit extensions     |
| Transcript-bound handshake negotiation               | §5.3 Agreed session capability set | **Steal** signed/hashed transcript binding to block silent capability downgrades |
| JSON Schema 2020-12 golden vector suite              | §8.2 `id-platform-conformance`     | **Steal** declarative, language-agnostic conformance vectors + receipt schemas   |

## 7. Annotations on the frozen Track D record

- **Annotation D7 (Track D §3 & §8.1 — Missing WASI/WIT Component Model comparison):** `WASI` appears **0** times in Track D. Comparing `IDEA-0446`'s capability-requirement expressions against WIT `world` imports/exports and WASI 0.2 baseline profiles strengthens the zero-widening static-check model and warns against unconstrained profile proliferation.
- **Annotation D8 (Track D §5 — Missing pre-flight version negotiation and downgrade protection):** `version negotiation` and `downgrade` each appear **0** times in Track D. Track D §5.3's agreed session capability set should explicitly bind the full pre-flight transcript (client offer, server requirement AST, and schema version) under a cryptographic digest/signature to prevent silent downgrade of optional security or verification capabilities.
- **Annotation D9 (Track D §8.2 — Language-agnostic golden vectors for `id-platform-conformance`):** Track D §8.2 outlines a conformance test kit without specifying a wire-level schema for non-Rust platform implementations. Grounding the kit in JSON Schema 2020-12 golden vectors (translatability, shortfall refusal, and downgrade rejection) makes conformance runnable across Web, Android, TUI, and hardware shells identically.

## 8. Verified sources (checked HTTP 200 on 2026-12-11)

- **S1.** WASI overview and standard worlds (WASI 0.2): <https://wasi.dev/>
- **S2.** Bytecode Alliance WebAssembly Component Model documentation: <https://component-model.bytecodealliance.org/>
- **S3.** WIT (Wasm Interface Type) specification (`world`, `import`, `export`, `resource`): <https://component-model.bytecodealliance.org/design/wit.html>
- **S4.** W3C WAI-ARIA Authoring Practices Guide (APG): <https://www.w3.org/WAI/ARIA/apg/>
- **S5.** IETF RFC 9110 — HTTP Semantics (Content Negotiation, §12): <https://www.rfc-editor.org/info/rfc9110/>
- **S6.** JSON Schema Draft 2020-12 specification: <https://json-schema.org/draft/2020-12>
- **Repo primary:** `doc/2026-12-02T19-30-00Z_research_track-d-platforms-components-caps-ecs/README.md` (§1, §2, §3, §5, §8).
  | Precedent mechanism | Track D counterpart | Verdict for ID |
  | --- | --- | --- |
  | WASI 0.2 standard `world` baselines & WIT `resource` | §3 (`IDEA-0446`) & §8.1 Tiers 0–4 | **Adapt** typed capability resources + small set of canonical baseline worlds |
  | WAI-ARIA APG role/state/keyboard contract | §1 Component translatability | **Steal** interaction-first semantic contracts independent of layout geometry |
  | RFC 9110 §12 content negotiation caveats | §5 Client pre-flight handshake | **Avoid** raw fingerprinting; use coarse profile tiers + explicit extensions |
  | Transcript-bound handshake negotiation | §5.3 Agreed session capability set | **Steal** signed/hashed transcript binding to block silent capability downgrades |
  | JSON Schema 2020-12 golden vector suite | §8.2 `id-platform-conformance` | **Steal** declarative, language-agnostic conformance vectors + receipt schemas |
