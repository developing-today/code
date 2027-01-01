# Design: the hosting-shape contract

This chapter is a design record: it states the hosting-shape contract for ID worlds — the four shapes a world package can live in, what the platform owes each shape, and the rules a shape change must obey. It names its tracking issue, [#18848](https://github.com/developing-today/code/issues/18848) (IDEA-0520), and its source chapter, [Scale, hosting shapes, and the long horizon](../research/research-scale-hosting.md), which holds the measurements and reasoning behind the contract. This chapter states the contract against which validation work is checked. The core shape enum, per-shape obligation struct, and graduation invariant checker now ship in `crates/id-worlds/src/instance_pool/mod.rs` (see "What exists today" below); end-to-end validation of every prose obligation per shape remains open under #18848.

## The discrepancy this record resolves

The filing of #18848 named three shapes — solo self-host, small-group host, hosted backstop. The source chapter names four. **The contract is four shapes.** The filing's "small-group host" conflated two shapes the chapter keeps apart because the platform owes them different things: a friend joining a home-hosted world by ticket (the host is the owner; guests are transient) and a community hub (the host is an operator serving many worlds for a community; succession and per-world isolation are the obligations). Any document, issue or test that states a shape count states four, or names the shapes it means.

## The four shapes

One world package runs in every shape. What changes between shapes is who operates the host, what the backstop is, and which platform obligations matter most — never the world's identity, journal or capability rules.

| #   | Shape                                                                                                                   | Who runs it            |
| --- | ----------------------------------------------------------------------------------------------------------------------- | ---------------------- |
| 1   | **Solo server** — a simple server on the user's own machine                                                             | the world's owner      |
| 2   | **Friend by ticket** — a friend connects by iroh ticket to a home-hosted world                                          | the owner, plus guests |
| 3   | **Community hub** — a hub hosts many worlds for a community                                                             | a community operator   |
| 4   | **Hosted backstop / central** — the Cloudflare Worker + per-tenant Durable Object plane, up to a big central deployment | the platform operator  |

## What the platform owes each shape

Each obligation below is stated so it can be checked: a validation run, a test or a review can answer it yes or no for a given build.

### Solo server

- **Zero-config start.** A fresh install starts the world with no required configuration beyond the world package itself.
- **Local custody.** The world directory and journal live on local disk, in the data directories of [Backup, restore and data directories](../operations/backup-and-restore.md).
- **Owner-runnable restore.** The restore drills of the backup contract are runnable by the owner, unaided, on the same machine.
- **Complete offline export.** An export produced with no network is complete: graph, blobs and journal, sufficient to restore the world elsewhere.

### Friend by ticket

- **Join by capability-bearing ticket.** A guest joins by presenting the ticket; the ticket is the authority, not an account on the host.
- **Pre-join facts.** Before joining, the guest is shown the pre-join facts surface (IDEA-0479): what world this is, who hosts it, and what joining grants.
- **Presence and chat as platform services.** Guests get presence and chat from the platform (IDEA-0482), not from per-app reinvention.
- **Honest unavailability.** When the host sleeps, the world is unavailable, and clients say so; no client presents stale state as live.

### Community hub

- **Per-world isolation evidence.** Worlds sharing the hub are isolated with evidence, not assertion: the many-worlds contention measurement (Cliff 6 of the source chapter) is the standing proof obligation.
- **Quotas as capabilities.** Per-world quotas are capabilities held and checked like other capabilities, per the Track I line of the source chapter.
- **Operator-as-participant tooling.** The operator administers the hub through the participant-facing tooling (IDEA-0478), not a separate privileged back door.
- **Host succession.** The community can move its worlds to a successor hub (IDEA-0483) as a shape-preserving operation; the hub is replaceable.

### Hosted backstop / central

- **Custody vocabulary verbatim.** The custody states of [Operating one graph across intermittent peers and hosted backstops](../research/research-operations.md) — saved / pending / accepted / retained-until — are surfaced to apps verbatim, never paraphrased into vaguer states.
- **A stated persistence floor.** Per-tenant D1 state and blob references are the persistence floor a hosted world can rely on.
- **Leave by export.** A world can leave the backstop for a solo server by the same export as any other shape change. Departure is a shape change, not a rescue operation, and needs no platform-operator assistance beyond the export itself.

## The invariant and the shape-change rule

- **Invariant.** A world's identity, journal and capability rules do not change when its hosting does.
- **Shape change is an operations event.** Moving a world between shapes is export, move, restore, re-announce — never an app change. An app that must be modified to survive a shape change is evidence of a platform bug.
- **One-shape features are platform bugs.** A feature that works in only one shape violates this contract; the defect is filed against the platform, not the shape.

## What exists today

Grounded in `crates/id-worlds/src/instance_pool/` and `crates/id-cli/src/cli/host.rs`:

- **Shape enum and wire spellings.** `id_worlds::instance_pool::HostingShape` defines the four variants `SoloLan`, `FriendTicket`, `CommunityHub`, and `HostedBackstop`, serialized as `solo_lan`, `friend_ticket`, `community_hub`, and `hosted_backstop` (`FromStr` also accepts kebab-case and the short aliases `lan`, `ticket`, `community`, and `hosted`).
- **Per-shape obligation type.** `HostingShape::obligations(self)` returns a `ShapeObligations` struct recording `shape`, `requires_endpoint_ticket`, `allows_custom_encrypted_relay`, `supports_multi_instance_pool`, `requires_central_hosted_custody`, and `preserves_world_id_on_graduation`.
- **Graduation invariant checker.** `verify_graduation_invariants(&GraduationSnapshot, &GraduationSnapshot) -> Result<(), GraduationError>` enforces that `world_id`, `journal_schema`, and `capabilities` stay identical across shape graduations (`SoloLan -> FriendTicket -> CommunityHub -> HostedBackstop`).
- **Controllers and CLI surface.** `LanGameHostController` and `InstancePoolOrchestrator` drive LAN hosting and multi-instance pool scaling, exposed through `id host lan` (`start`, `discover`, `ticket`, `status`) and `id host pool` (`status`, `spawn`, `route`, `scale`, `peers`, `drain`), alongside `id host migrate` (`run`, `prepare`, `apply`, `commit`, `rollback`) and `id host replica` (`place`, `status`, `list`, `remove`).
- **Still open under #18848.** End-to-end validation of every prose obligation per shape (solo-shape restore-drill validation, community-hub operator-as-participant succession, and hosted backstop custody verification).

## What this contract is not

- **Not a validation result.** No shape has yet been validated against this contract end to end; the solo-shape validation is the recorded next step on #18848, and each shape's validation files its gaps per shape.
- **Not the capacity-honesty surface.** Hosts reporting distance-to-cap (members, storage, fan-out) before refusals is IDEA-0521, a separate obligation that builds on the measured curves of the source chapter; this contract states only that the shapes exist and what each is owed.
- **Not the hosted edition's status.** The hosted shape's current implementation state is stated in [Design: hosted and serverless editions](hosted-editions.md) and [The hosted edition](../concepts/hosted.md); this chapter is the contract that state is measured against.

## Living specifications and CI contract

- Cross-shape capability invariance and guest portability follow the [WANTS protocol](../../crates/id-caps/WANTS_PROTOCOL.md) and the [Roc world Plaza Host ABI v1](../../examples/roc-world/ABI.md) (`16` `plaza_*` exports + linear `memory`, `plaza_abi_version() -> 1`, and paired startup profile getters `plaza_compiler_dialect_version() -> 1` for `roc-v1` and `plaza_state_codec_version() -> 1` for `utf8-text-v1`), alongside the browser [Roc Web Wasm ABI v1](../../examples/roc-web-wasm/ABI.md) (`14` `web_*` exports + linear `memory`, `web_abi_version() -> 1`, `12` required + `2` optional diagnostic exports `web_error_ptr`/`web_error_len`) and the native `x64musl` and `arm64musl` 3-callback stdio platform ([`roc-stdio/platform.roc`](../../examples/roc-stdio/platform.roc): `roc_init`, `roc_update`, `roc_view`).
- Scheduled checks and automation cadences are tracked in the [fleet schedule registry](../../../../doc/fleet-schedule-registry.md), with workspace verification wired in [id-check.yml](../../../../.github/workflows/id-check.yml) (daily at `41 8 * * *` / `08:41 UTC` plus `workflow_dispatch`, `5`–`60` minute per-job timeouts), Roc game verification in [id-roc-game.yml](../../../../.github/workflows/id-roc-game.yml) (daily at `17 7 * * *` / `07:17 UTC` plus `workflow_dispatch`), and flat patch-series delivery governed by [patch-series-exchange.md](../../../../doc/living/patch-series-exchange.md).
