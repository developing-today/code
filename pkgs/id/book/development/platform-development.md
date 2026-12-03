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

`id-caps::preflight::preflight` is a pure comparison of these records. It reports every disagreement by name. A used capability absent from the declaration or platform, an unavailable declared component, or an uncertified scan yields a blocking disagreement, so `PreflightReport::passes()` is false. A capability declared but not used is reported as non-blocking. The current V1 inputs are sets: required/optional expressions, ordered alternatives, and graceful degradation from the research design are not implemented by this checker.

This is a library function, not yet a command or wired serve-admission step: a caller must gather the three records and invoke it. It is not an authorization grant or a transport negotiation. The host still enforces the world's manifest and capability policy at runtime. Pre-flight tells an author which component or capability is missing before execution, while the host remains the authority that refuses an ungranted effect.

## Verify the examples

The declaration and pre-flight tests use two oracles: the signed declaration must verify against its public-key identity, and the three-way fixture comparison must name every mismatch while passing the compatible case.

```sh
cargo test -p id-caps gemini_declaration_validates_and_verifies
cargo test -p id-caps starter_apps_fixture_acceptance
```

The first test pins the Gemini declaration to the format and signature checks. The second scans real starter apps and compares their declared and used capabilities with the existing Roc world platform declaration. The module-level tests also pin the Roc world's component and capability catalogue to `platform.roc` and `ABI.md`.

## Further platform work

The broader platform chapter will add component translatability, declared specializations, capability composition, a reusable conformance kit, performance guidance for ECS-style simulations, and the terminal-plus-companion process. V1 reserves extension names for specializations, companion processes, and performance class; this chapter does not describe them as shipped features. The research synthesis and proposals are in [Platforms: declarations, translatability, and pre-flight](../research/research-platforms.md) and [Platform composition](../research/research-platform-composition.md). The first document is a dated snapshot against commit `f85a41c42d`; platform declaration #18876 and pre-flight #18877 landed afterward and are documented here from current code.

The tutorial's next step is to build a tiny platform from this declaration and pre-flight foundation, then grow it against the web shell's shared component contract. The current implementation details are in [`platform_declaration.rs`](../../crates/id-caps/src/platform_declaration.rs), [`preflight.rs`](../../crates/id-caps/src/preflight.rs), and the [shell contract](../../contract/shell-contract.v1.json).
