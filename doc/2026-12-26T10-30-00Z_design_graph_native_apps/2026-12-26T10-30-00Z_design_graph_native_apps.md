# Graph-native apps: names, blobs, code and art in one verified store

Epic: [#32431](https://github.com/developing-today/code/issues/32431). Reconciled with Drew's Dec 26 decisions on [admission, replay, sync and observability](https://github.com/developing-today/code/issues/32431#issuecomment-8092673776) and [override schemes and ranking](https://github.com/developing-today/code/issues/32431#issuecomment-8093059850). This document describes the target contract. A decision, a merged slice, verified acceptance and a live deployment are different states.

## Goal

Roc apps, their code, art and data are reusable graph objects. Hosts give the same declared effects on a single computer, a browser, between peers, and on the hosted Cloudflare deployment. Verify references and bytes, keep the local path useful offline, and let users inspect what they ran or resolved without relying on the current meaning of a name.

## Priority one: execution isolation and admission

Wasm provides isolation; the Roc platform supplies a narrow, host-mediated set of effects. There is no ambient network, file or clock authority. The pure browser ABI currently instantiates without imports; a future privileged platform still uses explicit, narrowly granted effects. Meeting the approved versioned ABI makes a module compatible, not admitted or proved safe.

| Input                                                | Admission path                                                                                                                                                                                         |
| ---------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| Actual Roc source submitted for unreviewed execution | Compile in the controlled build environment with pinned toolchain and dependencies. Automatically admit only the resulting checked artifact when isolation, declared effects and resource limits pass. |
| Reviewed or first-party compatible Wasm              | Use the same execution sandbox, host-effect checks and budgets after review or first-party admission. Link its source when available; otherwise label source unavailable.                              |
| Other prebuilt binaries or JavaScript                | Review or first-party only. Do not assume a raw artifact can run in the Roc/Wasm platform or open an unreviewed execution path.                                                                        |

Time and gas/fuel are core execution bounds, alongside memory, bandwidth, output and concurrency limits. Measure enforcement on the actual hosts; a validated module shape or a replay event count is not fuel metering. Treat guest output as data, and make cancellation and refusal visible. Privileged HTTP, file and other effects require clear warnings and controls; dependent libraries using them stay pinned until an update is approved. Preserve source, compiler, options, dependencies and output identities in the build record. Reports, takedown and security retraction act within each host's reach; an isolated device cannot receive a new decision until it reconnects. [Isolation](https://github.com/developing-today/code/issues/32438) · [Roc publishing](https://github.com/developing-today/code/issues/32439) · [Metering](https://github.com/developing-today/code/issues/32474)

## Identity, names and ranking

1. **Verify three separate facts.** The object ID verifies bytes; a binding proves a namespace owner or scoped delegate linked that name to that object; a signed server-hop receipt states what that server fetched or served. Independent custody receipts can branch or be missing. They do not mutate content IDs, confer namespace authority, or get silently promoted to proof of a complete path.
2. **Names may legitimately rebind.** Preserve the authorized binding history and the exact selection used by a release or replay. Distinguish a mutable label, an exact content reference, and an immutable published release manifest. Explicit namespace queries do not need global ranking.
3. **Global names are server defaults, not ownerless names.** Our hosted server provides a default typed resolver, with explicit namespace, object kind and applicable signature. Other hosts or users can select policy in their context. Score eligible candidates with configurable, versioned signals; a popular result cannot bypass owner authority, delegation limits, classification or retraction. A personal edit is not automatically a nomination as the server's default. Fork comparison, diff and merge are explicit; similarity is not identity or authority.
4. **Implement all three override schemes.** Start with the signed-record ladder. The specificity cascade and ranking-led selection are also selectable and can coexist by context. The ladder can fall through to the applicable ranked default; floating newest is a distinct mode. Record the chosen policy/version, context, rule, binding and exact object. Do not silently compose conflicting policies or rerank recorded runs. Same-major floating is a suggested initial option for intentional floating, not a rule that unpins a privileged library.
5. **Reproducibility depends on retained inputs.** A pinned algorithm and complete snapshot can reproduce order with canonical ties. Time-dependent trends can reconstruct exactly when their complete as-of inputs survive; rollups are approximate and should show their precision. Live or missing federated, Atlas or model state may permit only playback of the captured result. A time filter or classification filter alone does not guarantee an identical index or ranking. Store the available source, checkpoint, rule and result, subject to privacy.

[Names](https://github.com/developing-today/code/issues/32434) · [Override schemes](https://github.com/developing-today/code/issues/32435) · [Ranking](https://github.com/developing-today/code/issues/32463) · [Fork workflows](https://github.com/developing-today/code/issues/32464) · [Signed custody](https://github.com/developing-today/code/issues/32473)

## Read, transfer, cache and sync

- Read by exact hash or typed name through the host contract. Verify content/descriptors and, for a named result, its binding authority. An upstream is a source of bytes and evidence, not automatically the authority for a name. An authoritative negative or revocation, a peer miss, and an unavailable upstream have different handling. A permitted offline last-known answer is marked stale and cannot negate a known authoritative denial.
- Use one verified object-store interface, local before configurable peers/upstreams, with Cloudflare as the default for this deployment. Join duplicate requests, support bounded paging and verified large-range/chunk reads, and match the web and native outcomes. Do not require a cloud account or a central copy for local/private use.
- Include both declared and safely observed boot dependencies in verified packs. Put verified entries back into individually reusable local storage. An authored demo provides one or more representative input traces against a pinned build; it gives measurement and a playable example, not proof that all late dependencies were observed. Bound late reads independently.
- Applications can express cache intent; users and hosts control budgets, pins and retention. Keep mutable name state, private/account-bound data and immutable public bytes appropriately separated. A pinned version is available offline once its verified required closure is present and space permits. Report incomplete installs, quota refusal, eviction, and last-known freshness rather than claiming permanent offline availability.
- Sync eligible changes by default with no second opt-in. A local outbox preserves the gap until acknowledgement; on reconnect drain it promptly and idempotently using an available service worker or foreground client. If the browser is closed and cannot wake, resume on the next available client. Private records, credentials and unreleased dependencies are not published merely because they sync.

[Graph reads](https://github.com/developing-today/code/issues/32432) · [Large reads](https://github.com/developing-today/code/issues/32433) · [Store/adapters](https://github.com/developing-today/code/issues/32436) · [Boot/demos](https://github.com/developing-today/code/issues/32437) · [Offline/reconnect](https://github.com/developing-today/code/issues/32443) · [Host parity](https://github.com/developing-today/code/issues/32446) · [Cache policy](https://github.com/developing-today/code/issues/32476)

## Replay and official evidence

- **Exact playback or verification** opens the exact archived build and validator and supplies recorded effect outcomes, including bindings and dependency identities, at their recorded points. No live calls, writes, latest-name selection or fallback. If evidence is absent, describe the limitation rather than substituting current results.
- **A new playthrough on an older build** can use a permitted recorded stub, compatible adapter, or a labeled current answer. Keep a new run ID and record everything it actually used, including chosen objects and effect provenance. Mark old retracted references; preserve inspectability, distinguish a publication yank from a security quarantine, and do not turn a historical receipt into permission to distribute or automatically execute a disallowed artifact.
- **Public releases and official ranking** require verified, policy-eligible, durable dependency closure and independent evidence of the exact validator/build/settings and effect inputs. Do not require a central copy for every local run. Current verification of recorded effect structure alone is not authoritative graph validation.
- **Variant boards** identify the actual dependency set and configuration (including mode, rule/metric and settings/input setup), not each individual input sequence. Keep altered variants reachable without defaulting to them. An overall official view follows default published versions and aggregates across versions only with explicit comparability rules. A reproduced score does not prove a human played or that live server-only information was handled legitimately.

[Public closure](https://github.com/developing-today/code/issues/32442) · [Historical play and rankings](https://github.com/developing-today/code/issues/32445)

## Catalogue, resources and evidence

Publish built-ins' release manifests, compiled artifacts, source and eligible reusable art separately. Catalogue paging and per-publisher limits do not impose a total app-count cap. Report how many apps, releases and variants this server sees, as attributable lower bounds, not an exact federation-wide count.

Start with measured cold/warm requests and wire bytes, initialization time and a representative demo. Extend to correlated, redacted client/server/query spans, frame timing, cache and sync metrics, resource budget refusals and p50/p90/p99 with stated sample scope. Show source size, compiled size and actual transfer separately. A 5 MB internal warning is acceptable; no new universal size cap is selected, and existing safety checks are not silently removed. Telemetry exporters are optional; exclude private contents and raw credentials.

[Built-ins](https://github.com/developing-today/code/issues/32440) · [Catalogue](https://github.com/developing-today/code/issues/32441) · [Load measurement](https://github.com/developing-today/code/issues/32444) · [Observability](https://github.com/developing-today/code/issues/32474)

## Work order and evidence

| Sequence                                   | Evidence to record                                                                                                                                                |
| ------------------------------------------ | ----------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| 1. Isolation and resource enforcement      | Owned app exercises the allowed platform contract, refusal and bounded execution on supported hosts; compile and runtime receipts are separate.                   |
| 2. One graph-native reference app          | Typed Roc graph reads with bounded streaming, reusable verified art/code, demo inputs, web/native conformance, measured cold startup and network-disabled replay. |
| 3. Durable publication, authority and sync | Provenance and versioned manifests, cache/pin and reconnect fixtures, local/peer/Cloudflare adapters. Keep catalogue limits attributable.                         |
| 4. Historical play and score evidence      | Exact archived validators and graph effect verification first, then historical forks, variant boards and official comparable views.                               |
| 5. Broader selection and publisher rollout | Complete selectable policies and typed ranking, compare/fork tooling, reviewed Wasm and automated source admission after the isolation gate is proven.            |

### Initial merged slice

[#32449](https://github.com/developing-today/code/pull/32449) adds a browser `graph.get` handler with small-answer verification/caching, a name-binding route and offline replay of recorded graph answers. It is limited to 44 KiB per host event. The PR's reported tests use a small Wasm guest and simulated browser graph responses, plus the actual name handler in a Worker test. This does not establish a shipped Roc app, native/peer parity, verified authoritative ranked graph effects, or public deployment. Treat these gaps as open until the child issues cite exact evidence.
