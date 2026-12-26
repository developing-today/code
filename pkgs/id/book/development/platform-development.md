# Platform development: declarations and pre-flight

An ID platform is the execution environment a guest can rely on: the components it supplies and the capabilities it offers. A shell is a participant-facing client that presents a world and sends input under the shell contract. The same product can take part in both, but the declarations answer different questions: what can this environment provide, and what can this client present? See [Shells: terminal, web, native, hardware and tui](../concepts/shells.md) for the client contract.

The first step in developing a platform is to describe its offer. A declaration makes that offer inspectable before a guest runs. It does not grant capabilities by itself; the host's manifest and policy still determine what a particular world grants.

## ID/Roc app platforms vs cartridge machine profiles

Issue `#32083` establishes a hard boundary between three distinct categories in schemas, declarations, and Launchpad UI:

1. **ID/Roc app execution platform (`kind = "roc-app-platform"`, `roc_app_platform = true`)**: an environment such as `roc-world`, `roc-web-wasm`, `roc-html`, `roc-stdio`, `roc-gopher`, `roc-gemini`, `roc-telnet`, or `roc-ssh` that implements the general guest/presenter/host contract (`init`/`update`/`view` plus supported `records`/`wants`/`layout`/`snapshot`/`restore` and capabilities) and runs a measured strict majority (`runnable_count * 2 > eligible_count`) of ordinary eligible catalog apps with explicit numerator/denominator and grouped exclusion reasons. Promotion is gated **solely** through `#21467` (`id-platform-conformance`: [`pkgs/id/crates/id-caps/src/conformance_kit.rs`](../../crates/id-caps/src/conformance_kit.rs), [`pkgs/id/crates/id-caps/tests/platform_conformance_kit.rs`](../../crates/id-caps/tests/platform_conformance_kit.rs), and `scripts/platform_conformance_shortfall.py`).
2. **Cartridge machine profile / VM emulator runtime (`kind = "cartridge-machine"`, `roc_app_platform = false`)**: the 18 fixed-capability machine declarations under `pkgs/id/platforms/fantasy-console/` and 20 Contract #3 browser/Node adapters under `pkgs/id-explorer/platforms/` (`chip8`, `superchip`, `xochip`, `wasm4`, `tic80`, `uxn`, `zmachine`, `glulx`, `pico8`, `microw8`, `pyxel`, `vircon32`, `liko12`, `zzt`, `makecode-arcade`, `lowres-nx`, `nes`, `gb`, `gbc`, `gba`). These run their own supported cartridge, story, or ROM formats rather than ordinary ~8.4 MiB Plaza ABI v1 Roc catalog apps, and are never auto-promoted without `#21467` conformance evidence.
3. **Fixture / preview / clean-room subset (`kind = "fixture-subset"`, `roc_app_platform = false`)**: preserves upstream proper system names separately from honest guest API/ISA compatibility scope (`cartridge-runtime`, `clean-room-subset`, `homebrew-subset`, `fixture-preview`).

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

`gemini_platform_declaration` and `roc_world_platform_declaration` are transcriptions of two existing platforms, not a generic discovery service. Layered atop them, [`id-caps::session_synth::platforms`](../../crates/id-caps/src/session_synth/platforms.rs) now ships six built-in surface `PlatformDeclaration`s (`web_html`, `web_wasm`, `cli_terminal`, `roc-gemini`, `gopher`, `world_session`) verified end-to-end by `run_core_conformance_kit` (`verify_all_builtin_surfaces_conformance`) and served live over HTTP, Gemini, and `/id-world/1`.

## Check compatibility before running a guest

Pre-flight compares three claims:

1. **Declared:** the app manifest's required platform components and capabilities.
2. **Scanned:** capabilities the guest code can actually reach, plus whether that scan is certified.
3. **Offered:** components and capabilities copied from the platform declaration.

`id-caps::preflight::preflight` is a pure comparison of flat declared, scanned, and offered sets. It reports every disagreement by name. A used capability absent from the declaration or platform, an unavailable declared component, or an uncertified scan yields a blocking disagreement, so `PreflightReport::passes()` is false. A capability declared but not used is reported as non-blocking.

For richer app requirements, [`id-caps::cap_expr`](../../crates/id-caps/src/cap_expr.rs) (`IDEA-0446` / `IDEA-0534`) now implements the monotonic capability-requirement expression language (`Atom`, `AllOf`, `AnyOf`, `Prefer`, required vs optional clauses, and parameter narrowing) and [`preflight_with_expr`](../../crates/id-caps/src/preflight.rs) evaluates an expression document together with the static scan and platform declaration into an `ExprPreflightReport` with an explainable shortfall tree and narrowed grants. Alongside it, [`id-caps::specialization`](../../crates/id-caps/src/specialization.rs) (`IDEA-0447` / `IDEA-0533`) parses, validates, and evaluates Track D specialization manifests against offered platform capabilities, renders per-platform parity cards, and detects epoch parity drift (`detect_parity_drift`, `detect_upgrade_parity_drift`, `IDEA-0652`); [`id-caps::cap_agreement`](../../crates/id-caps/src/cap_agreement.rs) (`IDEA-0583` / `IDEA-0651`) adds BLAKE3 `SessionCapabilityAgreement`, `negotiate_preflight`, `remediate_shortfall`, `AgreementDiff`, `SilentNarrowingPolicy`, and `evaluate_approval_policy`; [`id-caps::composition_purity`](../../crates/id-caps/src/composition_purity.rs) (`IDEA-0653`) adds `evaluate_workspace_purity` and `evaluate_purity_regression_gate` alongside purity findings in [`ceiling_audit.rs`](../../crates/id-caps/src/ceiling_audit.rs); and [`id-caps::conformance_kit`](../../crates/id-caps/src/conformance_kit.rs) (`IDEA-0452` / `IDEA-0529` / `IDEA-0539`) provides reusable capability-honesty, specialization-parity, purity-envelope, and declaration-matrix fixture checks.

In Pass 4 (`#18437`), [`id-caps::session_synth`](../../crates/id-caps/src/session_synth/mod.rs) (`WorldPreflightManifest`, `synthesize_session_caps`, `verify_synthesis_symmetry`) and [`id-caps::lease_policy`](../../crates/id-caps/src/lease_policy/mod.rs) / [`id-caps::quota_cap`](../../crates/id-caps/src/quota_cap/mod.rs) (`LeasePolicyTable`, `QuotaCapToken`, `DrfScheduler`, layered over [`id-core::jini_lease`](../../crates/id-core/src/jini_lease/mod.rs)) connect to live runtime surfaces: HTTP (`id-web::default_home_routes::caps_preflight`: `GET /.well-known/id/world/{world_id}/preflight` with `ETag`/`304` and `POST /api/caps/{preflight,agreement-diff,purity-regression,parity-drift}`), Gemini (`id-platform-gemini::preflight`: `/.id-preflight` Parity Card and `/.id-preflight.json`), `/id-world/1` (`id-worlds::world_session::preflight` and `id-cli::commands::world::join`: query-phase `PreflightQuery`/`PreflightManifest`, `Join` `expected_agreement_digest` verification, and `Snapshot` `agreement_digest` echo), and `app.toml` (`id-cli::app_manifest`: optional `[capabilities.expr]`, `[specializations]`, and `[purity]` sections). Offline CLI preview is also wired as `id world preflight --manifest <FILE>` (with optional `--expect-manifest-digest <HEX>` and `--json`, contacting no host). Pre-flight is still not an authorization grant on its own — the host enforces the world's manifest and capability policy at runtime — and browser Parity Card rendering and live `WorldHub` `LeaseMap`/`DrfScheduler` background loops remain follow-up work (`IDEA-0668`, `IDEA-0669`).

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
cargo test -p id-caps cap_agreement::
cargo test -p id-caps specialization::
cargo test -p id-caps conformance_kit::
cargo test -p id-caps session_synth::
cargo test -p id-caps lease_policy::
cargo test -p id-caps quota_cap::
cargo test --test caps_preflight_runtime --features web
cargo test --test lease_quota_drf
```

The third command runs the tiny-platform fixtures above: the signed `tiny-notes` declaration validates, the inside-the-offer app passes with no disagreements, the `time.tick` app is refused with one named `NotOffered` disagreement, and an app requiring native `scene` output is refused with one `ComponentNotOffered` disagreement.

The first test pins the Gemini declaration to the format and signature checks. The second scans real starter apps and compares their declared and used capabilities with the existing Roc world platform declaration. The module-level tests also pin the Roc world's component and capability catalogue to `platform.roc` and `ABI.md`. The remaining commands exercise the Phase 4 Pass 1–4 library and live-transport contracts: `cap_expr` evaluation, `cap_agreement` handshake/remediation/approval policy, `specialization` parity & epoch-drift detection, `PurityLevel` / workspace purity regression gating, reusable `conformance_kit` checks, `session_synth` exact synthesis & multi-transport pre-flight parity across HTTP/Gemini/`/id-world/1`/`app.toml`, and `id-core::jini_lease` + `lease_policy` + `quota_cap` DRF scheduling.

## Compare declared web and native roles before testing a device

The [role preview example](../../crates/id-render/examples/role_preview.rs)
reports differences in declared roles by document path. Use a regular UTF-8
fixture (up to 1 MiB) checked into the ref you dispatch. In the command below,
replace `path/to/fixture.xml` with its path relative to `pkgs/id`, and
`YOUR_PUSHED_SHA` with the pushed commit you want to check:

```sh
ref=YOUR_PUSHED_SHA
fleet queue dispatch --repo developing-today/code --ref "$ref" \
  --command 'nix develop --accept-flake-config ./pkgs/id --command bash -c "cd pkgs/id && CARGO_INCREMENTAL=0 cargo run --locked -p id-render --example role_preview -- mac path/to/fixture.xml"' \
  --dispatch --json
```

Choose `mac`, `windows`, or `gnome` for one comparison, or `all` to compare
Web with all three native targets. A path shown as `<not rendered>` may
be intentionally excluded by a conditional. In the remote shell, use `-`
for the fixture argument and pipe or redirect UTF-8 markup into the command.
The same 1 MiB input limit applies to standard input.

For a fixture that should match on every target, replace the arguments
after the final `--` in the remote command with
`--json --check all path/to/fixture.xml`. The example writes one JSON object
with `schema: 1` and a `comparisons` array. Each rendered target lists its
`differences` by document path, with `web_role` and `native_role` fields.
A `null` role means that side did not render the path. If a target cannot be
previewed, its comparison carries an `error` instead.

Differences alone do not fail the command unless you supply `--check`. In
check mode a difference returns exit status 1 after the full report is
written, so an automated check can preserve its output for review. Invalid
or unreadable fixtures fail before writing a report; an unavailable target
also fails even without `--check`.

A zero-difference result only covers declared roles in these artifacts.
It does not prove accessible names, action identity, keyboard focus, or what
assistive technology announces.

### Role parity is not theme parity

The role preview compares the semantic roles declared by web and native preview artifacts. A matching button role does not establish that the two button styles have the same colors, visible focus, or usable contrast. The preview neither applies the portable theme cascade nor measures those visual properties.

The [portable theme decision](https://github.com/developing-today/code/blob/main/doc/2026-11-10_design_id5858.md) describes themes as token data, not executable style code. It specifies a per-token priority order: viewer accessibility, viewer preference, post, board, then platform default. A layer that does not supply a token leaves lower-priority values available. For example, if a board supplies both `surface` and `on-surface`, a viewer preference can replace only `surface`; a viewer accessibility override can still replace `on-surface`. Unrecognized custom tokens are not portable roles and should not be treated as a render failure.

Record the role preview and the theme check separately. For the latter, identify the actual host, resolved token values and the winning layer; then check focus visibility and foreground/background contrast in that rendered host. A green role preview alone is not evidence that the theme cascade is implemented on that host.

## Test accessibility as an interaction

Use one small portable scene to compare hosts: give a heading, two actions,
an image with an authored description, and a status update distinct text.
Change one item in place, open and close a modal where the host supports it,
and repeat at a size that forces the view to scroll. Check the content a
person can reach, not just whether a frame rendered.

| Host                 | Evidence we already have                                                                                                                                                                                                                                                                       | Next check that could change the release verdict                                                                                                                                                                                                                                                                   |
| -------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| Web semantic surface | The [HTML lowerer](../../crates/id-render/src/lower_semantic.rs) tests document-only focus styles and preserves accessible names and roles in its emitted markup.                                                                                                                              | Tab through a 390-pixel browser view with the toolbar or keyboard occupying space. Verify the focused control stays visible, activation works, and closing a modal returns focus to its invoker. See [WCAG 2.2 focus visibility guidance](https://www.w3.org/WAI/WCAG22/Understanding/focus-not-obscured-minimum). |
| Native Bevy shell    | The [headless renderer test](../../crates/id-native-shell/src/render.rs) verifies row order, stable entities, and plain text without duplicate fragments from visual styles. [Image descriptions](https://github.com/developing-today/code/pull/27313) have a separate native-name regression. | Capture the accessibility adapter's updates across one text change and one removal, then verify reading order, focus and names using a real desktop screen reader. A stable entity alone does not prove the OS adapter emitted a correct incremental update.                                                       |
| Terminal shell       | The [terminal text projection tests](../../crates/id-tui-shell/src/default_view.rs) confirm that content reaches a text-only view without escape controls.                                                                                                                                     | Operate the scene with a keyboard in text mode and a screen reader or serial transcript. Require one meaningful status line after a change and keep the previous context audible or visible. A plain transcript does not prove assistive technology announces it correctly.                                        |

Keep snapshots for names, roles, order and change/removal. Use interaction
checks for focus, keyboard activation and announcement behavior; matching an
HTML or node snapshot cannot establish those outcomes. Add coverage to the
existing [headless accessibility](https://github.com/developing-today/code/issues/22989)
and [adapter update](https://github.com/developing-today/code/issues/23402)
issues rather than opening parallel trackers. A canvas-only experience should
report the absence of a usable semantic alternative, not inherit a green
check from another host.

## Verify a wearable shortcut on the device

The [wearable checklist adapter](../../crates/id-core/src/wearable_checklist.rs)
has a local fixture for a 17-byte tap (one version byte and an opaque lookup
key). It does not carry note text or open a target on its own. [Exact Fleet
evidence](https://github.com/developing-today/fleet/actions/runs/49309934721)
covers local encoding and the fresh phone-side check. It does not prove that
any Tile, complication, or watch-to-phone delivery is shipped.

For [#22596](https://github.com/developing-today/code/issues/22596), use one
synthetic checklist ID with two similarly named items so a title match cannot
stand in for the selected ID. Start with a [Wear OS Tile
interaction](https://developer.android.com/training/wearables/tiles/interactions).
Repeat separately on a [WidgetKit accessory or
complication](https://developer.apple.com/documentation/widgetkit/creating-accessory-widgets-and-watch-complications).

| Step                                                              | What to record                                                                                                                                                          |
| ----------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Pin the second item from the phone; tap while unlocked and paired | The phone resolves the exact selected ID after a fresh reader check. The watch face never shows item content.                                                           |
| Lock or enter ambient mode; then interrupt pairing and restart    | Record the displayed face, whether the shortcut offered an action, and what reached the phone. Expect a generic ambient or locked face and no unauthorized open.        |
| Reconnect after revoking the grant or replacing the pin           | A retained launch can at most request a fresh check. It must not open the old item or change either item. Repeat with a currently permitted pin for a positive control. |
| Try compact and enlarged text and the available focus input       | Record visible labels, focus order, and the exact device outcome. Keep a phone-only route when device input or pairing is unavailable.                                  |

Attach the commit, both OS builds, device or emulator, pairing state, payload
bytes, and update count for the same sequence. Report adapter, emulator, and
on-wrist evidence separately; one platform's receipt does not clear the other.

## Further platform work

The Phase 4 capability and platform contracts landed across Pass 1 (2026-12-06: [`cap_expr.rs`](../../crates/id-caps/src/cap_expr.rs), [`specialization.rs`](../../crates/id-caps/src/specialization.rs), [`world_caps/purity.rs`](../../crates/id-caps/src/world_caps/purity.rs), [`composition_purity.rs`](../../crates/id-caps/src/composition_purity.rs), [`conformance_kit.rs`](../../crates/id-caps/src/conformance_kit.rs)), Pass 2 (2026-12-08: [`cap_agreement.rs`](../../crates/id-caps/src/cap_agreement.rs), epoch `detect_parity_drift`, workspace `evaluate_purity_regression_gate`, purity ceiling-audit findings), and Pass 4 (2026-12-11: [`id-core::jini_lease`](../../crates/id-core/src/jini_lease/mod.rs), [`lease_policy`](../../crates/id-caps/src/lease_policy/mod.rs), [`quota_cap`](../../crates/id-caps/src/quota_cap/mod.rs), [`session_synth`](../../crates/id-caps/src/session_synth/mod.rs), promoted optional `app.toml` sections, and live HTTP/Gemini/`/id-world/1` pre-flight endpoints), while `semantic_v2` landed in `id-render` via `#21537`. Offline `id world preflight --manifest <FILE>` preview has since landed in `id-cli`; what remains follow-up work is browser pre-flight Parity Card UX, `notes-wall` sidecar cutover and runtime `fs.sandbox.write` host export (`IDEA-0668`), live `WorldHub` `LeaseMap`/`DrfScheduler` background loops (`IDEA-0669`), ECS workload performance declarations, and the terminal-plus-companion process. V1 `PlatformDeclaration` still reserves the extension names `specializations`, `companion-processes`, and `performance-class`.

The research synthesis and proposals are in [Platforms: declarations, translatability, and pre-flight](../research/research-platforms.md) and [Platform composition](../research/research-platform-composition.md). Those two chapters are dated snapshots against commit `f85a41c42d` with dated status notes; platform declaration #18876, pre-flight #18877, and the Phase 4 `id-caps` contract and runtime modules landed afterward and are documented here from current code.

In Pass 4 (`#18437`), [`id-caps::session_synth`](../../crates/id-caps/src/session_synth/mod.rs) (`WorldPreflightManifest`, `synthesize_session_caps`, `verify_synthesis_symmetry`) and [`id-caps::lease_policy`](../../crates/id-caps/src/lease_policy/mod.rs) / [`id-caps::quota_cap`](../../crates/id-caps/src/quota_cap/mod.rs) (`LeasePolicyTable`, `QuotaCapToken`, `DrfScheduler`, layered over [`id-core::jini_lease`](../../crates/id-core/src/jini_lease/mod.rs)) connect to live runtime surfaces: HTTP (`id-web::default_home_routes::caps_preflight`: `GET /.well-known/id/world/{world_id}/preflight` with `ETag`/`304` and `POST /api/caps/{preflight,agreement-diff,purity-regression,parity-drift}`), Gemini (`id-platform-gemini::preflight`: `/.id-preflight` Parity Card and `/.id-preflight.json`), `/id-world/1` (`id-worlds::world_session::preflight` and `id-cli::commands::world::join`: query-phase `PreflightQuery`/`PreflightManifest`, `Join` `expected_agreement_digest` verification, and `Snapshot` `agreement_digest` echo), and `app.toml` (`id-cli::app_manifest`: optional `[capabilities.expr]`, `[specializations]`, and `[purity]` sections). Pre-flight is still not an authorization grant on its own — the host enforces the world's manifest and capability policy at runtime. Standalone offline `id world preflight` (`--manifest`, `--expect-manifest-digest`, `--json`) is shipped in `id-cli` (see [World commands: joining and playing](../reference/cli-worlds.md#preflight-offline-preview)); browser Parity Card rendering and live `WorldHub` `LeaseMap`/`DrfScheduler` background loops remain follow-up work (`IDEA-0668`, `IDEA-0669`).
The Phase 4 capability and platform contracts landed across Pass 1 (2026-12-06: [`cap_expr.rs`](../../crates/id-caps/src/cap_expr.rs), [`specialization.rs`](../../crates/id-caps/src/specialization.rs), [`world_caps/purity.rs`](../../crates/id-caps/src/world_caps/purity.rs), [`composition_purity.rs`](../../crates/id-caps/src/composition_purity.rs), [`conformance_kit.rs`](../../crates/id-caps/src/conformance_kit.rs)), Pass 2 (2026-12-08: [`cap_agreement.rs`](../../crates/id-caps/src/cap_agreement.rs), epoch `detect_parity_drift`, workspace `evaluate_purity_regression_gate`, purity ceiling-audit findings), and Pass 4 (2026-12-11: [`id-core::jini_lease`](../../crates/id-core/src/jini_lease/mod.rs), [`lease_policy`](../../crates/id-caps/src/lease_policy/mod.rs), [`quota_cap`](../../crates/id-caps/src/quota_cap/mod.rs), [`session_synth`](../../crates/id-caps/src/session_synth/mod.rs), promoted optional `app.toml` sections, and live HTTP/Gemini/`/id-world/1` pre-flight endpoints), while `semantic_v2` landed in `id-render` via `#21537`. Standalone offline `id world preflight` has shipped (`WorldCommand::Preflight`); what remains follow-up work is browser pre-flight Parity Card UX, `notes-wall` sidecar cutover and runtime `fs.sandbox.write` host export (`IDEA-0668`), live `WorldHub` `LeaseMap`/`DrfScheduler` background loops (`IDEA-0669`), ECS workload performance declarations, and the terminal-plus-companion process. V1 `PlatformDeclaration` still reserves the extension names `specializations`, `companion-processes`, and `performance-class`.
In Pass 4 (`#18437`), [`id-caps::session_synth`](../../crates/id-caps/src/session_synth/mod.rs) (`WorldPreflightManifest`, `synthesize_session_caps`, `verify_synthesis_symmetry`) and [`id-caps::lease_policy`](../../crates/id-caps/src/lease_policy/mod.rs) / [`id-caps::quota_cap`](../../crates/id-caps/src/quota_cap/mod.rs) (`LeasePolicyTable`, `QuotaCapToken`, `DrfScheduler`, layered over [`id-core::jini_lease`](../../crates/id-core/src/jini_lease/mod.rs)) connect to live runtime surfaces: HTTP (`id-web::default_home_routes::caps_preflight`: `GET /.well-known/id/world/{world_id}/preflight` with `ETag`/`304` and `POST /api/caps/{preflight,agreement-diff,purity-regression,parity-drift}`), Gemini (`id-platform-gemini::preflight`: `/.id-preflight` Parity Card and `/.id-preflight.json`), `/id-world/1` (`id-worlds::world_session::preflight` and `id-cli::commands::world::join`: query-phase `PreflightQuery`/`PreflightManifest`, `Join` `expected_agreement_digest` verification, and `Snapshot` `agreement_digest` echo), and `app.toml` (`id-cli::app_manifest`: optional `[capabilities.expr]`, `[specializations]`, and `[purity]` sections). Pre-flight is still not an authorization grant on its own — the host enforces the world's manifest and capability policy at runtime — standalone `id world preflight` (`--manifest`, `--expect-manifest-digest`, `--json`) has shipped for offline manifest preview (see [World commands: joining and playing](../reference/cli-worlds.md#preflight-offline-preview)), while browser Parity Card rendering and live `WorldHub` `LeaseMap`/`DrfScheduler` background loops remain follow-up work (`IDEA-0668`, `IDEA-0669`).
The app-side counterpart — starting with a portable guest and running one app across web, terminal, HTTP, Gemini and telnet plus a declared specialization — is [App development: start with a portable guest](app-development.md). The current implementation details are in [`platform_declaration.rs`](../../crates/id-caps/src/platform_declaration.rs), [`preflight.rs`](../../crates/id-caps/src/preflight.rs), [`world_presentation.rs`](../../crates/id-core/src/world_presentation.rs), [`cap_expr.rs`](../../crates/id-caps/src/cap_expr.rs), [`cap_agreement.rs`](../../crates/id-caps/src/cap_agreement.rs), [`specialization.rs`](../../crates/id-caps/src/specialization.rs), [`conformance_kit.rs`](../../crates/id-caps/src/conformance_kit.rs), [`session_synth/mod.rs`](../../crates/id-caps/src/session_synth/mod.rs), [`lease_policy/mod.rs`](../../crates/id-caps/src/lease_policy/mod.rs), [`quota_cap/mod.rs`](../../crates/id-caps/src/quota_cap/mod.rs), and the [shell contract](../../contract/shell-contract.v1.json).
