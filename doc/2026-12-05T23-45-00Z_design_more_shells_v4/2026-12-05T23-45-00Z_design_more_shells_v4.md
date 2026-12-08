# More shells v4 — third-party shells

Issue: [#6299](https://github.com/developing-today/code/issues/6299). Core topic: [#6279](https://github.com/developing-today/code/issues/6279); Phase 14 plan: [#6312](https://github.com/developing-today/code/issues/6312).
Author: lane **oc-code-08**, parent queue claim **27696**, 2026-12-05.
Status: refined outline and implementation breakdown, **not a shipped SDK, kit or registry**.

## Intent and entry

An independent author can build a shell against the same public contract, prove the subset it advertises, document optional device powers, and publish a discoverable listing without asking our hosted service for permission.

The entry condition is met: v3's outline merged in [PR #18650](https://github.com/developing-today/code/pull/18650), at `doc/2026-12-02T23-40-00Z_design_more_shells_v3/`. Its subsequent decisions on [#6298](https://github.com/developing-today/code/issues/6298) explicitly say [no board purchase for this design](https://github.com/developing-today/code/issues/6298#issuecomment-7447592206), [simulator evidence for software acceptance, physical evidence before hardware release](https://github.com/developing-today/code/issues/6298#issuecomment-7447592427), and [screen-shell priority when sharing the board](https://github.com/developing-today/code/issues/6298#issuecomment-7447592696). None requires hardware work here.

Sibling boundaries:

- [v1 #6296](https://github.com/developing-today/code/issues/6296), PR #8243: capability statements, offline reader/reconnect, first native/hardware slices. Closed; its suite packaging #10931 is also closed.
- [v2 #6297](https://github.com/developing-today/code/issues/6297), PR #12816: native/TUI completion and shared conformance. Suite extension #12821 is closed; packaging #12819 remains separately owned. v4 does not reopen platform selection or GA packaging.
- [v3 #6298](https://github.com/developing-today/code/issues/6298): the embedded shell and its transport/card/input workflow. Open for its own slices, not a blanket blocker on this outline or a public software kit.

## Scope and non-goals

**In scope:** a version-pinned public conformance kit; an author guide documenting the existing F13.7 capability-provider interfaces and ceiling model; a shell-listing profile on the existing discovery/registry line, with offline-verifiable evidence and explicit compatibility.

**Non-goals:** implement a shell or new SDK/runtime; create a new frame, provider protocol or in-band negotiation; create a competing registry; guarantee all languages/platforms; certify security from a passing transcript; execute downloaded shells/providers during discovery; require app stores, central signing approval, accounts, paid infrastructure or hardware purchases/tests. Native release engineering stays with v2; firmware/OTA stays with the platform line.

Local-first always: kit execution, listing inspection and provider examples must work against an owned local world without our network. Anyone can host/mirror listings at any scale or publish them p2p. Our hosted instance is a public backstop, not an authority or dependency. Transport placement must not change the claimed frame semantics, delegation or conformance oracle.

## D1 — Public kit, not another conformance engine

Package the **existing** contract, checker, suite and representative sessions behind a documented external-author entry point. Reuse #10931/#12821; do not fork their assertions into a badge generator. The kit accepts an author's capability statement, recorded session and behavioral evidence for its named workflow. A positive transcript is necessary but not sufficient: join/read/act, disconnect/offline read where claimed, reconnect with history identity or fresh snapshot, staleness and unsupported-feature handoff must actually be exercised for the declared subset.

The kit produces a machine-readable result recording exact contract version/revision and digest, kit version/source digest, shell artifact identity, declared subset/exclusions, target platform, workflow results, evidence hashes and failures. It must distinguish **passed**, **failed**, **unsupported/incompatible**, and **not exercised**; omission cannot become a pass. The first implementation fixes the exact report schema and command in the public-kit child before publishing examples. Fixtures include a working minimal shell session and deliberate false capability claims, malformed frames, incompatible contracts and continuity failures. Simulator evidence is labelled as such and cannot imply a hardware-release result.

**Verified when:** a clean checkout using only documented public dependencies can run the entry point offline after fetching its pinned inputs, accept the golden fixture, reject the negative fixtures, and reproduce the same semantic result. The oracle is the pinned contract plus independently stated workflow expectations, not a report compared to itself.

## D2 — Capability-provider SDK means documenting shipped seams first

A shell presents frames; a provider offers a device/platform power. These are separate claims even when distributed in one binary. The author guide must identify actual shipped APIs, registration/manifest shape, invocation and result/error handling, reconnect/unregister/revocation behavior and ceiling enforcement, with a minimal worked provider and a refusal path. It must say which functions are public/stable versus internal or unavailable; no invented language SDK or generated binding is advertised.

Current contract v1 revision 22 already contains `provider_offer`, `provider_reply` and `provider_request`; this supersedes the historical v1/v2 outline's assumption that in-band offers still await a revision. Document these shipped messages and their manifest/registry relationship, without adding another negotiation protocol. The F12.4 provider registry is static, not an arbitrary third-party plugin loader; documenting an executor adapter must not promise dynamic host registration. A listing, successful conformance run or provider advertisement is **not** a grant. The world and device/user authorization path retain their own checks; effective authority never exceeds the applicable ceiling/delegation. Secrets and device keys do not enter public examples, session transcripts or reports. A fake local provider is sufficient for the guide and cannot claim a real device effect.

**Verified when:** the guide's local walkthrough uses current exported interfaces, succeeds within an explicit test grant and fails above its ceiling or after revocation. Any unavailable public seam is named as a gap in the child rather than silently documented as shipped.

## D3 — Shell registry is a listing profile, not installation or authority

Use the existing registry/discovery publication mechanisms for worlds/programs rather than a hosted-only shell database. A shell listing identifies publisher, shell/artifact version and content digest, source/install location, license, supported targets, contract compatibility pins, capability statement and exclusions, optional provider declarations, kit report/evidence digests, provenance and observed freshness. The registry child selects the actual existing record family and additive profile from current code before implementation; this outline does not assert that a shell record type already ships.

Separate publisher self-attestation from a verifier's independently reproduced result. A mirror can carry both without upgrading either to a security certification. Readers verify content and publisher attribution using the existing publication trust mechanism, display unknown/unverified/stale evidence, and apply their own adoption policy. Delisting/suspension affects discovery on that registry; it does not remotely revoke a local installation or grant world powers. Offline mirrors must disclose the head/freshness they observed, not promise current global revocation knowledge.

**Verified when:** the same fixture listing and evidence can be published/imported and inspected locally and on two independently configured registry instances with identical semantics; corrupt evidence, incompatible pins and unknown publishers are not shown as verified. Discovery never starts a downloaded executable or provider.

## D4 — Compatibility and versioning

Keep shell artifact version, contract version/revision, kit version and listing-profile version independent. Start with **exact tested contract pins**, not an invented SemVer compatibility range. A new contract revision needs a new result before a listing can claim it; old results remain attributable to their old artifact and contract. Unknown required fields/profiles or incompatible contract pins fail closed for a compatibility claim. Optional extension metadata may be preserved but grants no behavior or authority. Unsupported presentation features are explicit exclusions/handoffs, never silently called complete.

No automatic permanent badge: evidence remains immutable and version-specific. A changed binary, statement, provider behavior or workflow invalidates reuse of the old result for the changed artifact. Re-running the kit is required; a registry can retain historical results marked by their pins. The first kit/profile implementations own migration fixtures and document any field evolution; they cannot broaden contract compatibility by changing a listing alone.

## Trust boundaries and failure cases

| Boundary                     | Required behavior                                                                                                    |
| ---------------------------- | -------------------------------------------------------------------------------------------------------------------- |
| Untrusted shell → world      | Parse/check frames and authorize actions under the existing contract; listing trust cannot bypass this.              |
| World/provider → device      | Existing ceiling, consent and revocation enforcement; a provider declaration does not authorize invocation.          |
| Publisher → registry/mirror  | Authenticate attributable publication and content; no automatic install, execution or platform approval.             |
| Kit report → reader          | Bind evidence to artifact/statement/contract; label self-report vs reproduction, unsupported and unexercised claims. |
| Offline replica → adoption   | Reveal observed head/staleness; no claim of globally current delisting or revocation.                                |
| Hosted backstop → local user | Same contract and decisions; loss of hosted service cannot prevent local kit use or owned-world operation.           |

## Questions decided or explicitly deferred

No decision is waiting on Drew or another owner.

| Question                                               | Disposition and reason                                                                                                                                                                                                    | Revisit point                                                                               |
| ------------------------------------------------------ | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------- |
| Must authors register centrally or earn our signature? | **No.** Plural/self-hosted publishing and Phase 14 local-first parity prohibit a central admission dependency.                                                                                                            | Only a separately scoped optional verifier service, never a prerequisite.                   |
| Is a transcript enough for certification?              | **No.** v1/v2 require behavioral completion as well; kit evidence is subset-specific, not a safety certificate.                                                                                                           | Add workflow fixtures when a new capability is claimed.                                     |
| Which languages get new SDKs?                          | **Deferred, no new SDK commitment.** Document current exported seams first; language demand and binding gaps need evidence.                                                                                               | Provider-guide child records concrete missing seam and files a bounded follow-up if needed. |
| Do we add provider negotiation/new frames?             | **No new protocol in v4.** Revision 22 already carries offer/request/reply messages; document those rather than preserving stale v1/v2 out-of-band-only prose. Contract changes belong to the contract track/F11.12 gate. | A demonstrated unrepresentable workflow, not convenience alone.                             |
| Exact report/profile schemas and executable command?   | **Deferred to their bounded implementation children**, with the required fields/negative fixtures above fixed as constraints. Avoid specifying a second incompatible schema before checking shipped APIs.                 | Kit child before publishing the report; registry child before adding the profile.           |
| Is physical hardware required now?                     | **No.** Adopt the three recorded v3 decisions; fake-device software evidence does not certify hardware release.                                                                                                           | A hardware-release issue names exact target, board/cost and physical evidence.              |
| Does hosted quota design block local work?             | **No.** Live #1067 is closed, unlike historical v1/v2 snapshots. Consume the actual quota implementation if a hosted path is added; invent no quota semantics here.                                                       | A hosted integration names the current API and its tests.                                   |

## Bounded next steps

The linked children below are the implementation deliverable, not prerequisites for closing this **outline** issue. The public-kit and provider-guide children are independently actionable; the registry child depends on the kit's evidence schema. No dependency on all of #6298 or #12819 is introduced.

| Child                                                                                            | Native relationship                 | Live pilot task at filing                             | Bounded done check                                                                                                              |
| ------------------------------------------------------------------------------------------------ | ----------------------------------- | ----------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------- |
| [#20318 public conformance kit](https://github.com/developing-today/code/issues/20318)           | Parent #6299                        | **27698**, queued at filing; claimed at readback      | External golden plus negative profile fixtures, machine report, independently assessed workflow evidence; no hosted dependency. |
| [#20319 capability-provider author guide](https://github.com/developing-today/code/issues/20319) | Parent #6299; independent of kit    | **27699**, queued at filing; claimed by 23:45Z review | Current-API local walkthrough plus ceiling/revocation refusal evidence, no invented SDK seam.                                   |
| [#20320 portable shell-listing profile](https://github.com/developing-today/code/issues/20320)   | Parent #6299; **blocked_by #20318** | **27700**, queued at filing; claimed by 23:45Z review | Pinned report/listing positive and negative fixtures, same semantic result locally and on two independent registries.           |

All three were enqueued in `repo-health-code-pilot` with urgency 70 in the filing pass; native relations were read back via GitHub. By the reviewer's 23:45Z readback all three tasks were **claimed by other lanes** (27698 at 23:41:41Z, 27699 at 23:41:54Z, 27700 at 23:42:03Z). Before that readback, `fleet queue block` refused the then-unclaimed registry task; this worker never claimed it or reported it as queue-blocked. Its native dependency and packet scope explicitly require #20318 first. No parent claim state was changed. See `verification.md` for the acceptance mapping and readback snapshot.

## Evidence and search provenance

- Live reads on 2026-12-05: #6296–#6299, #10931, #12821, #789 and #1067. #789 (F13.7) and #1067 (quotas) are closed; closure alone is not proof of an external-author SDK.
- Machine authority: `pkgs/id/contract/shell-contract.v1.json` is version 1 revision 22. Additive changes bump revision; breaking frame/field changes require a new version/ALPN. Shells ignore unknown server frame kinds/fields per the wire contract; this is distinct from refusing an unsupported **verification claim** or listing profile.
- `pkgs/id/contract/shell-suite.v1.json` catalogs six shells; `pkgs/id/crates/id-worlds/src/shell_contract.rs` provides `CapabilityStatement`, `check_transcript` and `check_suite`. The current checker validates vocabulary/declarations and frame occurrence, not actual rendering or durable behavioral completion, and does not validate provider names against the registry. `Unrecorded` is not currently a failure. The strict public profile must close these claim/reporting gaps without misrepresenting the existing PASS.
- `pkgs/id/crates/id-cli/src/commands/world.rs::check_suite_file` and `pkgs/id/crates/id-cli/src/cli/world.rs` expose `id world contract --check-suite FILE` and `--check FILE`. The runner accepts external manifests with relative transcript paths but uses its embedded contract, not the manifest's contract path. Pin and report that actual contract; reuse this command rather than inventing a parallel checker.
- `pkgs/id/crates/id-caps/src/world_caps.rs::{ProviderManifest,ProviderRegistry}` is a static registry. `pkgs/id/crates/id-native-shell/src/providers.rs::{ClientProviderExecutor,ProviderAdapter,LocalBounds}` is an existing executor seam, not a separately shipped SDK. Host broker internals in `pkgs/id/crates/id-worlds/src/world/provider_broker.rs` stay internal; `pkgs/id/tests/provider_registry_exit_proof.rs` records registry/ceiling constraints. Provider guide examples can reuse `pkgs/id/crates/id-native-shell/tests/provider_file_read_e2e.rs` as authority evidence without promising dynamic registration.
- No standalone external shell catalog/profile or SDK package was found by read-only exploration. Guest examples under `pkgs/id/examples/` are guest ABI examples, not shell SDKs. Book shell counts/revisions lag machine data; the kit child corrects the author-facing references it touches. All proposed public packaging/listing behavior above remains unshipped until the linked children land.
- Atlas **public-surface**, effective disclosure ceiling **shareable**: query `third party shells v4 conformance capability provider registry 6299 6298`, query_id `01a2488f-9708-784f-83d0-cad71e396a83`; exact FTS `6299`, query_id `01a24890-58c0-720a-b436-59560230148b`. Both returned no shareable hits (withheld candidates are not public evidence). Live records above take precedence; a search miss proves no absence.

**Outline acceptance oracle:** every #6299 acceptance item maps to a section here; each child has bounded done checks, native parent/dependency readback and a live pilot queue task. No runtime build or hardware test is claimed by this documentation-only change.
