# Platform development: declarations and pre-flight

An ID platform is the execution environment a guest can rely on: the components it supplies and the capabilities it offers. A shell is a participant-facing client that presents a world and sends input under the shell contract. The same product can take part in both, but the declarations answer different questions: what can this environment provide, and what can this client present? See [Shells: terminal, web, native, hardware and tui](../concepts/shells.md) for the client contract.

The first step in developing a platform is to describe its offer. A declaration makes that offer inspectable before a guest runs. It does not grant capabilities by itself; the host's manifest and policy still determine what a particular world grants.

## Start with the declaration

`id-caps::platform_declaration` implements the v1 platform declaration. A declaration names a platform, its signing identity, monotonically increasing epoch, contract version, issue and optional expiry times, the components it provides, and the catalog capabilities it offers. The signed record's digest is its content address.

| Field                     | What it records                                                                                                             | V1 check                                                                      |
| ------------------------- | --------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------- |
| `platform`, `identity`    | Human platform label and the Ed25519 public-key identity that signs the declaration; the key is authority, the label is not | Name is non-empty; signature verifies against the identity                    |
| `epoch`, `version`        | Declaration revision and platform contract version                                                                          | A recorded epoch only moves forward                                           |
| `issued_at`, `expires_at` | When the declaration becomes current and, optionally, when it expires                                                       | An expiry must be later than issue time                                       |
| `components`              | The components the platform can present or implement                                                                        | Non-empty, unique names                                                       |
| `offered_capabilities`    | The world capabilities available through this platform                                                                      | Non-empty, unique names from the `world_caps` catalogue                       |
| `reserved_extensions`     | Extension families saved for later format versions                                                                          | V1 requires `specializations`, `companion-processes`, and `performance-class` |

The Gemini builder is a small existing example. Its declaration names a Gemini TLS server and HTML gateway, then lists the layout capabilities those components can support. A platform developer supplies the platform's own key and the next epoch:

```rust
let identity = ProviderIdentity::from_verifying_key(&signing_key.verifying_key());
let declaration = gemini_platform_declaration(identity, next_epoch, issued_at);
let signed = SignedPlatformDeclaration::sign(declaration, &signing_key);
signed.verify_and_validate(previous_epoch)?;
```

The `SigningKey` above is the platform operator's private key, stored outside the declaration. The test fixture uses a fixed key only to exercise the signing path; a real platform must use its own protected key. `verify_and_validate` checks the signature, format fields, catalogue membership, reserved-extension set, expiry, and the forward-only epoch rule. The test oracle is the validator's stable refusal code for each invalid declaration, paired with the signed sample's successful verification.

`gemini_platform_declaration` and `roc_world_platform_declaration` are transcriptions of two existing platforms, not a generic discovery service. The declaration module validates and signs the record; it does not yet register platforms, expose a lookup endpoint, or deliver the record to a client. Those runtime and admission steps remain separate work.

## Check compatibility before running a guest

Pre-flight compares three claims:

1. **Declared:** the app manifest's required platform components and capabilities.
2. **Scanned:** capabilities the guest code can actually reach, plus whether that scan is certified.
3. **Offered:** components and capabilities copied from the platform declaration.

`id-caps::preflight::preflight` is a pure comparison of flat declared, scanned, and offered sets. It reports every disagreement by name. A used capability absent from the declaration or platform, an unavailable declared component, or an uncertified scan yields a blocking disagreement, so `PreflightReport::passes()` is false. A capability declared but not used is reported as non-blocking.

For richer app requirements, [`id-caps::cap_expr`](../../crates/id-caps/src/cap_expr.rs) (`IDEA-0446` / `IDEA-0534`) now implements the monotonic capability-requirement expression language (`Atom`, `AllOf`, `AnyOf`, `Prefer`, required vs optional clauses, and parameter narrowing) and [`preflight_with_expr`](../../crates/id-caps/src/preflight.rs) evaluates an expression document together with the static scan and platform declaration into an `ExprPreflightReport` with an explainable shortfall tree and narrowed grants. Alongside it, [`id-caps::specialization`](../../crates/id-caps/src/specialization.rs) (`IDEA-0447` / `IDEA-0533`) parses, validates, and evaluates Track D specialization manifests against offered platform capabilities and renders per-platform parity cards, while [`id-caps::conformance_kit`](../../crates/id-caps/src/conformance_kit.rs) (`IDEA-0452` / `IDEA-0529` / `IDEA-0539`) provides reusable capability-honesty, specialization-parity, purity-envelope, and declaration-matrix fixture checks.

These remain pure library functions, not yet CLI commands or wired `id serve` admission endpoints: a caller must gather the records and invoke them, and runtime host enforcement plus client pre-flight endpoints remain follow-up work. Pre-flight is not an authorization grant or a transport negotiation; the host remains the authority that enforces the world's manifest and capability policy at runtime.

### Compound file + HTTP advisory

Both pre-flight report types expose `disclosures`, separate from blocking
compatibility failures. `CompoundDisclosure::ScopedFsPlusHttp` has stable code
`compound.exfiltration.scoped_fs_plus_http` and explicit `message()` text:
scoped file contents can leave through allowed HTTP requests, even GET query
parameters. The flat report checks prospective `(declared ∪ scanned) ∩ offered`
capabilities; the expression report checks only actual satisfied grants, not
unchosen alternatives or dropped optional requirements. Offers alone do not
trigger it. Notices never change `passes()` or grant authority.

A consumer can display the existing report's advisory before asking for consent:

```rust,ignore
for disclosure in &report.disclosures {
    println!("{}: {}", disclosure.code(), disclosure.message());
}
```

This is an observable library reporting seam, **not rendered consent or runtime
exfiltration enforcement**. No production `fs.scoped` provider is registered by
this change. Per-user/cross-world scope escalation and host-specific elevated
UX remain follow-up work under #21498 (IDEA-0582). See the
[decision and verification contract](../../../../doc/2026-12-11T15-25-00Z_design_id-compound-fs-http-disclosure/2026-12-11T15-25-00Z_design_id-compound-fs-http-disclosure.md).

## Surface kinds shared with the web shell

`WorldSurface` is the shared presentation vocabulary in `id-core`; its `kind` tags are the source contract. A platform declaration's `components` list is the platform's offer, not another copy of the wire schema. The web shell currently renders screen grids and trusted forms directly. It presents the deterministic text projection for other surface kinds, so that fallback does not mean the shell has a native presenter for them. The component names below are this example's platform labels; V1 pre-flight compares names and does not enforce a global kind-to-component registry.

| `WorldSurface` kind | Web-shell behavior                                                                      | Native component in the tiny offer |
| ------------------- | --------------------------------------------------------------------------------------- | ---------------------------------- |
| `screen`            | `world-surface.ts` renders the bounded cell grid.                                       | Offered as `screen`.               |
| `text`              | `world.ts` shows the line-oriented `frame.data` text projection.                        | Offered as `text`.                 |
| `form`              | `world-form.ts` builds trusted controls from validated form data.                       | Offered as `form`.                 |
| `scene`             | Uses the deterministic text projection; the web shell has no native scene presenter.    | Not offered.                       |
| `audio`             | Uses the deterministic text projection; the web shell has no native audio presenter.    | Not offered.                       |
| `widget`            | Uses the deterministic text projection; the web shell has no native widget presenter.   | Not offered.                       |
| `media`             | Uses the deterministic text projection; the web shell has no native media presenter.    | Not offered.                       |
| `semantic`          | Uses the deterministic text projection; the web shell has no native semantic presenter. | Not offered.                       |

The tiny web platform below offers `screen`, `text`, and `form`. An app can still receive a text projection of a scene, but an app that requires a native `scene` component does not pass pre-flight on this platform. The distinction lets the declaration say exactly what the platform can present while keeping the shared surface format forward-compatible.

## Build a tiny platform

This example — the `tiny-notes` fixture in `preflight.rs` — builds a small web platform with three presentation components and two capabilities. It uses only the current V1 fields, signs the declaration with a test/operator-held key, validates it, and runs pre-flight for an app inside the offer and for apps that need an unoffered capability or native surface.

```rust
let declaration = PlatformDeclaration {
    format_version: PLATFORM_FORMAT_VERSION,
    platform: "tiny-notes".to_string(),
    identity: ProviderIdentity::from_verifying_key(&signing_key.verifying_key()),
    epoch: 1,
    version: ContractVersion { major: 1, minor: 0 },
    issued_at: 1_700_000_000,
    expires_at: None,
    components: vec![
        "screen".to_string(),
        "text".to_string(),
        "form".to_string(),
    ],
    offered_capabilities: vec!["chat.say".to_string(), "records.read".to_string()],
    reserved_extensions: RESERVED_EXTENSIONS
        .iter()
        .map(|name| (*name).to_string())
        .collect(),
};
let signed = SignedPlatformDeclaration::sign(declaration, &signing_key);
signed.verify_and_validate(None)?;
```

Every offered name is a `world_caps` catalogue capability, as the validator requires, and the reserved-extension set is the full V1 set. The fixed key in the fixture only exercises the signing path deterministically; a real platform signs with its own protected operator key.

Pre-flight then takes the offered side from the signed declaration itself — `preflight_against_declaration` copies the declaration's components and offered capabilities, so the check runs against exactly what the platform signed:

```rust
// Declared and scanned: the app needs `chat.say` on the `screen` and
// `form` components, and its scan reaches exactly that. This passes.
let report = preflight_against_declaration(&declared, &scanned, &signed.declaration);
assert!(report.passes());

// The same app also reaching `time.tick` is refused, and the one
// blocking disagreement names it: subject `time.tick`, kind
// `NotOffered`, present on the scanned side.
let report = preflight_against_declaration(&declared, &scanned_with_tick, &signed.declaration);
assert!(!report.passes());
```

The tiny-platform tests also require a native `scene` component and verify that pre-flight reports exactly one `ComponentNotOffered` disagreement. A text projection remains available, but it does not satisfy an app that explicitly requires the native component. The fixture demonstrates the pure declaration/pre-flight API only; it does not register the platform, admit a guest, or grant anything at runtime.

## Verify the examples

The declaration and pre-flight tests use two oracles: the signed declaration must verify against its public-key identity, and the three-way fixture comparison must name every mismatch while passing the compatible case.

```sh
cargo test -p id-caps gemini_declaration_validates_and_verifies
cargo test -p id-caps starter_apps_fixture_acceptance
cargo test -p id-caps tiny_platform_fixture
cargo test -p id-caps --test platform_conformance_kit
cargo test -p id-caps cap_expr::
cargo test -p id-caps specialization::
cargo test -p id-caps conformance_kit::
```

The third command runs the tiny-platform fixtures above: the signed `tiny-notes` declaration validates, the inside-the-offer app passes with no disagreements, the `time.tick` app is refused with one named `NotOffered` disagreement, and an app requiring native `scene` output is refused with one `ComponentNotOffered` disagreement.

The first test pins the Gemini declaration to the format and signature checks. The second scans real starter apps and compares their declared and used capabilities with the existing Roc world platform declaration. The module-level tests also pin the Roc world's component and capability catalogue to `platform.roc` and `ABI.md`. The last four commands exercise the Phase 4 library contracts: `cap_expr` expression evaluation and `preflight_with_expr`, `specialization` TOML parsing/validation/evaluation against `notes-wall/specializations.toml` across all eight platforms, `PurityLevel` / dual-vector composition checks, property-based algebraic laws, and the reusable `conformance_kit` runner.

## Further platform work

The foundational library contracts for capability-requirement expressions ([`cap_expr.rs`](../../crates/id-caps/src/cap_expr.rs)), specialization manifests ([`specialization.rs`](../../crates/id-caps/src/specialization.rs)), the 6-level purity lattice and dual-vector embed/integrate rules ([`world_caps/purity.rs`](../../crates/id-caps/src/world_caps/purity.rs), [`composition_purity.rs`](../../crates/id-caps/src/composition_purity.rs)), and the core conformance fixture runner ([`conformance_kit.rs`](../../crates/id-caps/src/conformance_kit.rs), [`tests/platform_conformance_kit.rs`](../../crates/id-caps/tests/platform_conformance_kit.rs)) landed in `id-caps` on 2026-12-06. What remains follow-up work is runtime and wire integration: wiring `preflight_with_expr` and `evaluate_specializations` into `id serve` admission and client pre-flight endpoints (`/.well-known/id/world/{id}/preflight`, Gemini `.id-preflight`, `id world preflight`), promoting `[specializations]` into `AppManifest` (`app.toml`), component translatability lowerers (`semantic/2`), ECS workload performance declarations, and the terminal-plus-companion process. V1 `PlatformDeclaration` still reserves the extension names `specializations`, `companion-processes`, and `performance-class`.

The research synthesis and proposals are in [Platforms: declarations, translatability, and pre-flight](../research/research-platforms.md) and [Platform composition](../research/research-platform-composition.md). Those two chapters are dated snapshots against commit `f85a41c42d` with dated status notes; platform declaration #18876, pre-flight #18877, and the Phase 4 `id-caps` contract modules landed afterward and are documented here from current code.

The app-side counterpart — starting with a portable guest and running one app across web, terminal, HTTP, Gemini and telnet plus a declared specialization — is [App development: start with a portable guest](app-development.md). The current implementation details are in [`platform_declaration.rs`](../../crates/id-caps/src/platform_declaration.rs), [`preflight.rs`](../../crates/id-caps/src/preflight.rs), [`world_presentation.rs`](../../crates/id-core/src/world_presentation.rs), [`cap_expr.rs`](../../crates/id-caps/src/cap_expr.rs), [`specialization.rs`](../../crates/id-caps/src/specialization.rs), [`conformance_kit.rs`](../../crates/id-caps/src/conformance_kit.rs), and the [shell contract](../../contract/shell-contract.v1.json).
