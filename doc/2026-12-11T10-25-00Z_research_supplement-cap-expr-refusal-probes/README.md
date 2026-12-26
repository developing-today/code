# Supplement — Capability-Requirement Expression Languages, Explainable Refusal Trees, and Runtime Probes

- **Programme:** ID Research Fan-Out (`developing-today/code#18437`) — research-supplement workstream, tracked by `developing-today/code#21513` (under `developing-today/code#20785`)
- **Annotates:** Track D record, §3.1–3.5 & §5.1–5.3 — [`doc/2026-12-02T19-30-00Z_research_track-d-platforms-components-caps-ecs/README.md`](../2026-12-02T19-30-00Z_research_track-d-platforms-components-caps-ecs/README.md)
- **Cells covered:** `D13`–`D15` (batch `21513-b12`)
- **Date (UTC):** `2026-12-11`
- **Method & citation discipline:** Every external claim cites a live-verified primary specification or canonical reference URL (all URLs in §6 verified HTTP 200 on `2026-12-11`). Inference is marked as inference. Strictly additive: edits no frozen track record, changes no inventory status, closes nothing.

## 1. Why this supplement exists

Track D §3 defines an EBNF capability-requirement expression language (`IDEA-0446`) and §5 defines a 4-step client pre-flight handshake with structured refusal trees. Three real-world systems provide battle-tested lessons for making ID's capability negotiation both **sound** (zero privilege widening) and **understandable** to users when a shell cannot satisfy a world's requirements: OS sandboxing ABIs (**Linux Landlock**, **seccomp-bpf**, **FreeBSD Capsicum**), **WASI Component Model WIT worlds**, and **PubGrub** conflict-driven explanation trees.

## 2. OS & Component-Model capability negotiation precedents

### Linux Landlock & seccomp-bpf (sources S1, S5)

- **Best-effort ABI negotiation (Landlock, source S1):** A process queries the running kernel's highest supported Landlock ABI version before constructing its ruleset and masks out access flags unavailable on older kernels — cleanly separating **required** confinement from **best-effort** hardening without crashing on kernel version skew.
- **Irreversible monotonic restriction (Landlock & seccomp-bpf, sources S1, S5):** Once a Landlock ruleset or `seccomp` filter is installed (with `PR_SET_NO_NEW_PRIVS`), neither the process nor its children can ever widen capabilities. This directly mirrors Track D §3.3's **zero-widening invariant**: every runtime attenuation or delegation must be a strict subset of the granted scope.

### FreeBSD Capsicum (source S2)

- **Capability mode (`cap_enter`) + explicit rights per descriptor:** Capsicum drops ambient global filesystem/network namespaces entirely and attaches fine-grained bitmasks (`CAP_READ`, `CAP_WRITE`, `CAP_LOOKUP`) to individual file descriptors (source S2). **Lesson for ID:** Pre-flight capability probes must distinguish between _ambient host features_ (e.g., terminal supports Kitty graphics) and _attenuated resource handles_ (e.g., read-only handle to one graph subtree).

### WASI Component Model WIT Worlds (source S3)

- **Typed import/export worlds (source S3):** WIT defines a `world` as an explicit set of typed `import` interfaces (capabilities required from the host) and `export` interfaces (entry points provided by the app). Linking fails statically before execution if any required import is missing or has an incompatible type signature. **Inference for ID:** Modeling `app.toml` capability expressions as typed WIT-like import requirements lets pre-flight negotiation run purely on manifest metadata before downloading or instantiating app bytecode.

## 3. Explainable refusal trees — lessons from PubGrub (source S4)

When a world declares a disjunction such as `(render.kitty_graphics AND audio.pcm) OR (render.tui_braille AND audio.none)` and a client fails pre-flight, returning a flat `"missing capability"` error leaves users and authors stuck. **PubGrub** (source S4) solves an analogous problem in package dependency resolution by recording **incompatibility derivations** and collapsing them into a minimal human-readable explanation tree:

- **Minimal failing witness:** Instead of dumping every missing optional branch, report the **shortest unsatisfied conjunction** or the **closest satisfiable alternative** (e.g., _"World requires `render.kitty_graphics` OR `render.web_canvas`; your shell `id-tui` lacks both, and fallback `render.ascii_grid` is not declared by this world"_).
- **Machine-readable + prose dual output:** Emit a structured JSON/CBOR shortfall tree (`RefusalNode::AllFailed`, `RefusalNode::MissingCap { name, required_scope, offered_scope }`) alongside a deterministic 1-sentence user summary so shells can render localized, actionable diagnostics.

## 4. Runtime probes vs. static pre-flight

- **Static pre-flight (mandatory capabilities):** Evaluated strictly before loading app code; failure aborts with an explainable refusal tree.
- **Runtime probes (optional capabilities):** Evaluated only for capabilities explicitly declared `optional = true` in `app.toml`, returning a frozen boolean/handle snapshot at session start so pure/deterministic apps cannot observe mid-session capability flapping unless they explicitly subscribe to `#12921` capability-change notices.

## 5. Summary Design Matrix

| Precedent              | Core Mechanism                                     | Direct Application to ID Track D                                      |
| ---------------------- | -------------------------------------------------- | --------------------------------------------------------------------- |
| Linux Landlock (S1)    | Kernel ABI query + monotonic non-widening rulesets | Versioned host capability-profile negotiation + zero-widening check   |
| FreeBSD Capsicum (S2)  | Drop ambient namespace; per-handle rights mask     | Separate shell-feature probes from attenuated object handles          |
| WASI WIT Worlds (S3)   | Static typed import/export world contracts         | Pre-flight manifest validation before bytecode fetch/instantiation    |
| PubGrub (S4)           | Conflict-driven minimal incompatibility trees      | Structured `RefusalNode` diagnostics for failed pre-flight handshakes |
| Linux seccomp-bpf (S5) | Irreversible filter stacking (`NO_NEW_PRIVS`)      | Composed platform layers can only narrow, never expand, child grants  |

## 6. Verified Primary Sources

- **S1:** Linux Kernel Documentation, _Landlock LSM: Unprivileged Access Control_ — <https://docs.kernel.org/userspace-api/landlock.html>
- **S2:** University of Cambridge, _Capsicum: Practical Capabilities for UNIX_ — <https://www.cl.cam.ac.uk/research/security/capsicum/>
- **S3:** Bytecode Alliance, _WebAssembly Component Model — WIT Design_ — <https://component-model.bytecodealliance.org/design/wit.html>
- **S4:** PubGrub-rs, _PubGrub Version Solving & Explainable Error Reporting_ — <https://github.com/pubgrub-rs/pubgrub>
- **S5:** Linux Kernel Documentation, _Seccomp BPF (Secure Computing with Filters)_ — <https://docs.kernel.org/userspace-api/seccomp_filter.html>
- **Capability mode (`cap_enter`) + explicit rights per descriptor:** Capsicum drops ambient global filesystem/network namespaces entirely and attaches fine-grained bitmasks (`CAP_READ`, `CAP_WRITE`, `CAP_LOOKUP`) to individual file descriptors (source S2). **Lesson for ID:** Pre-flight capability probes must distinguish between _ambient host features_ (e.g., terminal supports Kitty graphics) and _attenuated resource handles_ (e.g., read-only handle to one graph subtree).
- **Minimal failing witness:** Instead of dumping every missing optional branch, report the **shortest unsatisfied conjunction** or the **closest satisfiable alternative** (e.g., _"World requires `render.kitty_graphics` OR `render.web_canvas`; your shell `id-tui` lacks both, and fallback `render.ascii_grid` is not declared by this world"_).
  | Precedent | Core Mechanism | Direct Application to ID Track D |
  |---|---|---|
  | Linux Landlock (S1) | Kernel ABI query + monotonic non-widening rulesets | Versioned host capability-profile negotiation + zero-widening check |
  | FreeBSD Capsicum (S2) | Drop ambient namespace; per-handle rights mask | Separate shell-feature probes from attenuated object handles |
  | WASI WIT Worlds (S3) | Static typed import/export world contracts | Pre-flight manifest validation before bytecode fetch/instantiation |
  | PubGrub (S4) | Conflict-driven minimal incompatibility trees | Structured `RefusalNode` diagnostics for failed pre-flight handshakes |
  | Linux seccomp-bpf (S5) | Irreversible filter stacking (`NO_NEW_PRIVS`) | Composed platform layers can only narrow, never expand, child grants |
- **S1:** Linux Kernel Documentation, _Landlock LSM: Unprivileged Access Control_ — <https://docs.kernel.org/userspace-api/landlock.html>
- **S2:** University of Cambridge, _Capsicum: Practical Capabilities for UNIX_ — <https://www.cl.cam.ac.uk/research/security/capsicum/>
- **S3:** Bytecode Alliance, _WebAssembly Component Model — WIT Design_ — <https://component-model.bytecodealliance.org/design/wit.html>
- **S4:** PubGrub-rs, _PubGrub Version Solving & Explainable Error Reporting_ — <https://github.com/pubgrub-rs/pubgrub>
- **S5:** Linux Kernel Documentation, _Seccomp BPF (Secure Computing with Filters)_ — <https://docs.kernel.org/userspace-api/seccomp_filter.html>
