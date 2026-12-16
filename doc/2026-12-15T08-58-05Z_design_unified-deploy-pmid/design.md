# Design of record — unified deploy/release system + PM/ID platform unification

- **Kind:** design record (dated record; point-in-time, appended while the work is active, not rewritten later)
- **Date:** 2026-12-15
- **Programme:** unified PM/ID platform + fleet deploy/release system
- **Epic:** [code#25896](https://github.com/developing-today/code/issues/25896)
- **This record's issue:** [code#25897](https://github.com/developing-today/code/issues/25897) (series item 2)
- **Directive:** Drew, 2026-12-14 12:32 CST; execution approved 2026-12-15 ("write the issues the designs make the prs and get it all deployed").
- **Inputs:** the prior-art synthesis, deployment census, and tag-convention analysis of 2026-12-14 (goal workspace records), reconciled against the directive.
- **Status:** design of record. Implementation proceeds through the dependency-ordered series filed on the epic (#25897–#25914).

This document is the superset design: every useful feature any prior design proposed is
carried in §4, deduplicated. Where Drew's 2026-12-14 directive changes a prior ruling, the
change is marked explicitly as a supersession in §5 (C1–C12) — nothing is silently dropped.

---

## 1. The directive, restated

One system for all PM and fleet workers/endpoints, one app+website surface, two apps:

- **PM** — manages the fleet and development; carries the hosted solution's admin-ID tasks;
  handles deploys and the "outside".
- **ID** — the client-side/user app; in-app admin for its own domain: graph management,
  enable/disable settings, favorites, block / redact / remove, retention changes on apps
  or ID objects. Cross-cutting powers (IP blocking, network-wide sweeps) may live in
  either app.

Platform rules:

- **Feature flags** have one consistent home, are used routinely, and support canary /
  alpha / beta / prerelease / test / percentage rollouts with inspectable results.
  Evaluate OpenFeature + OpenTelemetry first; the flag system must run on Cloudflare
  (no laptop dependency beyond temporary first setup). Both PM and ID expose flag
  screens appropriate to their roles. If the open library is lacking, improve it, pick
  a better one, or roll our own — with the reasoning recorded.
- **Data:** push to R2, then archive into Drive, by default.
- **Deploys:** IaC (OpenTofu / Cloudflare versions) by default. Anything live but not
  under controlled deploy gets backported into one (import; avoid destroy/recreate).

The deploy/release model (the core):

- **Git tags are the system of record.** All builds, deployments, and artifact generation
  run through the `fleet` binary: `fleet build`, `fleet deploy <unit>`,
  `fleet pre-release`, `fleet release`. Every OpenTofu deploy executes inside Fleet:
  `fleet deploy widget` ensures the current SHA is pushed to GitHub, selects the right
  configuration, and deploys.
- `fleet release` accepts a prerelease repo version, or a flag meaning "from the current
  SHA: complete prerelease, then immediately release."
- Every deploy creates tags and a release; every deploy has a version; the **repo version
  updates on every deploy**; deploys marked latest carry the repo version. Opt-out of
  auto-latest must exist.
- Version scheme: major stays **0**; a **full deploy** (marked latest, deploys everything
  except built-in exclusions) bumps repo **minor**; any other deploy bumps repo **patch**.
  Each changed unit (deployment / app / library / binary) also gets its own granular
  version bump and tag; all tags for one release point at the same commit. Feature-branch
  deploys increment a build counter carried in prerelease/build metadata overloaded with
  branch/ref, SHA, actor, and datetime; redeploying the identical unit with no intervening
  deploy does not increment, intervening unrelated deploys do raise the repo patch and
  the build counters. Tags + version files are the record; GitHub Releases are artifact
  carriers, not the model.
- `fleet build` in a directory tags a unique local build version and marks dirty state;
  a dirty tree (or dirty deploy directory) fails the build unless `--commit` or
  `--dirty` is passed.
- **Automation:** GitHub Actions runs the whole system through the fleet binary with at
  most ~2 repo secrets (1Password + Bitwarden access); everything else is fetched by
  fleet itself. The Action only boots and obtains fleet one of three ways: compile the
  current ref, pull the ref's binary from an artifact store, or download a pinned fleet
  version. The process is portable — anything that can push a tag can run a release —
  and the CI host is replaceable later (Cloudflare Artifacts, npm, OCI, Google).
- **Enrollment:** Nix flakes are the preferred enrollment unit for
  libraries/apps/binaries/deploys (purity); "deploy everything" runs every deploy
  derivation (`nix run` of the equivalently named flake app). The system must also run
  from a scratch Dockerfile/Nix environment with the 1–2 secrets plus a few env vars
  (datetime, workflow id + attempt, actor). Exclusions are built into the derivation,
  not environment variables.
- **Manual deploys are allowed** — encouraged for brand-new things and quick fixes —
  but are a precursor: the standardized deploy must be able to import what was done
  manually. Nothing stays outside the repo. The hotfix path for existing units is
  running `fleet deploy` locally, not waiting on a workflow.

Census first: inventory everything deployed in Turso, on the laptop, in Cloudflare, at
Porkbun, on GitHub, and in Google Cloud. No system unhandled; everything ends up working
through the fleet binary end to end.

---

## 2. Terminology — three different things are called "tags" and "versions"

The estate uses overlapping words for unrelated mechanisms. This design uses the
following terms, and only these:

| Term             | Meaning in this design                                                                                                                                                                          | Not to be confused with                                                                                                                              |
| ---------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Release tag**  | A git tag of the form `<unit>/vX.Y.Z` (or `repo/vX.Y.Z` for the repo unit) — the system of record for builds, deploys, and releases (§6).                                                       | —                                                                                                                                                    |
| **ID graph tag** | A data tag inside the ID graph (`doc/2026-11-08T06-25-00Z_design_tag_scope`) — user data classification, scoped and propagated inside the graph. Release machinery never reads or writes these. | Release tags.                                                                                                                                        |
| **Wire version** | The ID protocol's (major, minor) envelope pair with additive-only minors and highest-mutual negotiation (code#5809). A runtime compatibility mechanism between ID peers.                        | Release versions. The ID _app_ has a release version like every other unit; its _protocol_ has wire versions. Both exist; neither implies the other. |
| **Deploy**       | One run of `fleet deploy` against one or more units, producing generations/version bumps/tags per §6–§7.                                                                                        | A release point under the old #5790/#11177 cadence (see C1/C3).                                                                                      |
| **Release**      | A pipeline stage, not a human ceremony (§5, C5): a prerelease version promoted by `fleet release` and marked latest (unless opted out).                                                         | The pre-2026-12-14 meaning of a deliberate, accountable tag-cutting act. The attestation that made that act honest is retained (§4 items 7–9).       |
| **Unit**         | Anything independently versioned and deployable: a deployment, app, library, or binary enrolled per §10. The repo itself is a unit named `repo`.                                                | A systemd unit (called "service" here).                                                                                                              |
| **Generation**   | One installed instance of a unit on a target, from the append-only generation log; rollback repoints between generations (§4 item 17–19).                                                       | A version. A generation carries a version; many generations may exist per version across targets.                                                    |
| **Door**         | A route module of a hosted Worker fronting one capability (decisions door, queue door, …). Hosted services fold in by doors, not by rewrite (§4 item 30).                                       | A separate Worker per capability.                                                                                                                    |

---

## 3. Current state (census summary, 2026-12-14)

The full census is series item 3 (#25898); its gaps are being closed by a dedicated
pass. The facts the design depends on:

- **Cloudflare** (account `234b866b99ce2b142d7963d8d139cbfa`): 3 zones (security.cab
  active; developing.today and developing-today.com pending the Porkbun NS switch);
  **36 live Workers**, ~20 with no deploy workflow at all (manual wrangler), the rest
  on per-unit hand-written Actions workflows; 7 worker custom domains on security.cab;
  5 real D1 databases (fleet-queue, fleet-dispatch-jobs, fleet-conductor,
  decision-events, cold-store-manifest) plus placeholder IDs in committed wrangler
  configs; R2 bucket `hatch-personal-large-files` live, `pki-artifacts` pending the
  PKI Terraform apply; **none of it under IaC control** — the only IaC root
  (`infra/cloudflare/`, PR #25639) is written but never applied.
- **Turso** (org dezren39): inventory unverified at census time (transport). Known:
  Scaler plan, overages disabled 2026-12-11; the Turso-side fleet-queue database's
  existence/retirement after the D1 cutover is unverified either way — the single most
  important open Turso fact for this programme.
- **Porkbun**: 47 domains across two accounts (standing record); the automation key
  sees only security.cab; security.cab's authority is split-brain (Cloudflare zone
  active, Porkbun zone file still listing Porkbun NS).
- **GitHub**: developing-today/code carries **138 workflow files** — the de-facto
  deploy system, hand-authored per unit, no shared fleet deploy path, no tag-driven
  releases, Actions secrets sprawled per workflow. Tag conventions emergent (§6).
  GitHub Releases essentially unused (zero in code, hatch, hatch-personal).
- **Google Cloud**: identity plane only (OAuth clients, two service accounts across
  projects `muse` / `developing-today-fleet`); no workloads in any fleet record;
  console-managed, no IaC.
- **Laptop** (`amd`): pm-stack aggregator, OpenCode server, laptop-agent/recovery
  stack, bridge services — running as user services; NixOS config is the one real
  declarative control plane, with a known build failure outstanding (2026-12-07).

The backport list (§11) is drawn from the census's uncontrolled inventory: everything
live and controlled by nothing declarative is a candidate for import into `fleet
deploy`, in the recorded order.

---

## 4. Superset feature list — everything prior art proposed, carried forward

Numbering is stable within this record; implementation issues cite these numbers.

### Versioning & tags

1. **Derived, never hand-maintained versions** from git history (git-describe
   grammar), baked into the artifact at build time; packaged builds receive the
   version from the release tooling where the history exists (#8566, #5790 §1).
2. **Per-unit prefixed semver tags** `<app>/vX.Y.Z`; short app names for all units
   under one policy; unit names unique across the estate — fix the name on
   collision, never the policy (#5790).
3. **0.x discipline:** first tag `0.1.0`; minor = feature, patch = fix; no major
   bumps until a separate 1.0 decision (#5790).
4. **Prerelease grammar:** `X.Y.(Z+1)-dev.N+g<shorthash>` on main, branch slug
   dot-joined into the single build-metadata section on feature branches; the
   `+g<hash>` guarantees no two commits share a version string; the form sorts
   after its parent tag and before its own release (#8566). Extended by the
   directive's build-counter and metadata overloading — see §6.
5. **Repo-level tag at release points** naming "the repo as it stood, tested
   together", annotated with the list of unit tags cut with it (#11177 §5).
   Cadence and shape superseded — see C1/C2; the annotation survives.
6. **Repo prerelease tags on deploys** are allowed and never make a deploy a
   release (#5790 refinement). Boundary redefined — see C5.
7. **Attested tags:** the annotated tag message carries a machine-readable
   `release-attestation:v1` block — app, version, commit, gate identity, one
   `run:` line per judged workflow (name, run id, success, head SHA), actor,
   tool + its derived version, UTC timestamp (#11177 §4).
8. **Release ledger:** an append-only JSONL release log beside the generation
   logs mirroring the tag attestations; **the tag wins on any disagreement, and
   the disagreement itself is reported** (#11177 §4).
9. **Refusal, fail-closed:** release refuses any failed precondition (commit not
   on main, gate not green for the exact commit, version violating the
   discipline, tag name taken by a different commit); deploy refuses a
   release-claiming deploy whose artifact lacks an attested tag at its source
   commit; an unreadable attestation is a nonexistent attestation (#11177
   §§2, 6). Reworked for automatic bumps — see C4.
10. **Releases are tag builds only;** the built artifact must self-report the
    clean version or the release is recorded as failed, never quietly re-tagged
    (#11177 §4; fleet README procedure rule 3).
11. **Attestation = the existing main-gate:** `release-gate.sh`'s
    watched-workflow verdicts for the exact commit (with the ancestor rule for
    nightly-scheduled workflows), plus a per-app evidence workflow recorded as
    registry data for apps the watched set doesn't cover (#11177 §3, #1782).
12. **Grandfathering:** tags cut under earlier pipelines (mcpx/v0.1.0) stand as
    that unit's version; the next release follows the workflow (#11177 §7).
13. **Self-reporting artifacts:** what a target runs is read from the deployed
    binary's own `Derived version:` line — never from paperwork (#5790 §1
    rule 5, #5766).
14. **Release manifest (proposed, #13307):** source tree + immutable asset +
    SHA-256 + bootstrap pin + required capabilities + book revision, with one
    observation per deployed component; a channel may deliberately lag with a
    named owner, reason, and next probe.
15. **fleet-static distribution:** static-binary GitHub prereleases with checksum
    assets, static-linkage + capability gates at publish, a bootstrap pin
    (URL + sha256) consumed by fresh-seat provisioning, daily automated publish
    tracking main (#14999, fleet book). Distribution shape superseded — see C8.

### Deploy mechanics

16. **One deploy actor, one target registry; one definition, many renderers**
    (systemd / launchd / Cloudflare / container pin) (#5766, 2026-11-04
    services-layer design). Actor placement superseded — see C6.
17. **Generations:** per-service Nix profile whose `current` link is the unit's
    only ExecStart target; a deploy is build → install generation → write unit
    → reload → restart only that unit → health check → flip back on failure
    (deploy.py).
18. **Rollback is a repoint, never a rebuild** — at the previous distinct
    generation (services) or a retained version id (Workers); rollback refuses
    when no previous generation exists (deploy.py, #1828).
19. **Append-only generation log per target** (generation id, source rev,
    artifact, timestamp, actor); current/previous derived by folding; status
    reads the log (deploy.py).
20. **Sandbox class:** profiles under persistent home; a `restore` verb
    re-links rendered units after a host recycle with no registry needed
    (#5770).
21. **Cloudflare versions flow:** upload ≠ deploy; versions tagged
    `git-<sha12>` / `gha-<sha12>` with the full SHA in the message;
    `?deployable=true` pre-check; deployments created at an explicit
    percentage; post-deploy verification requires the requested version serving
    100% **and** `/healthz` ok — a mismatch is an error to inspect, not an
    automatic rollback (#1828, CF-1 #14866).
22. **0% candidate staging + exact-commit gate:** stage the candidate at 0%,
    call its `/version` with an explicit version override, require the response
    to equal the merge SHA before promoting to 100%; verify the normal route
    after promotion; restore the previous version if that fails (CF-1 / U6
    gate).
23. **Bootstrap exception, named:** a first-ever Worker deploy goes through the
    plain deploy path (creates version 1 + its deployment together); the
    versions flow governs everything after (#1829, #18233).
24. **Secrets gathered impurely at deploy time, by name only** (SOPS for the
    account id, Bitwarden for tokens), passed through the environment, never in
    the repo, the Nix store, arguments, or logs; rotation = stage replacement
    under a temporary name → deploy with it → update the stable entry after
    verification → revoke the old (#1828).
25. **The pipeline writes the registry:** deploy state (`lastDeployedCommit`,
    deploy mode, workflow) is written back by the release pipeline itself,
    race-safe against parallel releases of different units (#14941, #15041).
26. **Daily drift census:** read-only comparison of deployed commit vs main for
    every registered unit (drift-census).
27. **Uniform entry surface:** `just deploy-<name>` → `nix run .#<name>-deploy`
    for every Worker (#1828). Entry point superseded — see C7; retained as the
    sanctioned manual precursor, importable into the standard deploy.
28. **Teardown safety:** the versions flow is not a reconciler; removing a
    Worker or a data-bearing KV/R2/D1/DO is a separate reviewed manual
    operation, never a config-absence side-effect (#1828).

### PM/ID platform

29. **Hosted editions at parity:** PM service, ID, and the fleet tool each get
    a workable Workers edition that is a primary edition, not a reduced sibling
    (2026-11-12 direction; #9078).
30. **One Worker, one hostname, route modules** for a hosted service — modules
    share one data model and one auth seam instead of multiplying deploy
    surfaces (#9079 §1); existing Workers **fold in by doors, not by a
    rewrite** (PM platform core §7).
31. **Cloudflare is the system of record for managing; machines are capability
    providers** that connect and report — nothing that needs no machine
    capability waits for a machine (PM platform core §§1–2).
32. **Tenancy planes:** one central tenancy DB (accounts, bindings, registry,
    roles — no content, no keys, no tokens), one Turso DB per tenant, one
    public plane; per-board Durable Objects keyed by boardId; jurisdiction is
    a property of the object name and fails closed (#9083, #9079).
33. **Board data in the tenant Turso DB; D1 rejected for board data** — one
    store family, one schema, both editions read the same world (#9079 §3,
    #6815). Scoped against the live D1 doors — see C9.
34. **Single writer of record per board across editions**, enforced by a lease
    - fencing epoch checked before every mutation batch (#9079 §5, #9060 §10).
35. **Hosted collector on Cron Triggers** with per-board serialization, ingest
    cursors, and rate-budget state; fail-soft per board (one board failing
    never empties the pool) (#9079 §3).
36. **Live state as a derived cache:** BoardDO holds rebuildable view state +
    presence and fans out change notices; the DB is the record, the DO is a
    cache with subscribers (#9079 §2).
37. **SSO:** GitHub/Google/Microsoft login, our own OIDC provider with roles
    (owner/orchestrator/agent/read-only) and account linking; hosted services
    validate RP tokens against the provider's JWKS and map subjects to
    `binding_id`s, failing closed on unmapped/inactive/cross-tenant callers
    (#9077, #1253, fleet-hosted).
38. **Offline-first app:** device keeps the app + last state; offline actions
    go to a named outbox and are applied exactly once on reconnect (PM platform
    core §4).
39. **One intake for everything the owner says:** a note, a bug, and a change
    are one intake item (words verbatim, about, urgency, issue-vs-session);
    routing is a table keyed by kind + capability; the source of truth is
    GitHub, read back identically everywhere (PM platform core §5).
40. **Roadmaps read from where they live:** curated rows in
    `planning/roadmaps/`, work from the issues under each capability's labels;
    moving an issue between phases is a label change (PM platform core §6).
41. **Unified push:** one subscription registry, one sender owning one VAPID
    pair, a union class taxonomy with one producer of record per class,
    per-endpoint preferences on one surface, the (Android) app as a first-class
    endpoint, event-driven triggers, writer-stamped send timestamps, a
    zero-endpoint sentinel that raises on non-push surfaces, and a census read
    (#14084).
42. **PM data model shared by both editions:** board registry, hierarchy
    edges, primary-parent rule, Metadata model, genealogy read model +
    sentence renderer (#9060, #9070).

### Feature flags

43. **OpenFeature API in code** — one evaluation API everywhere, the backend
    behind a pluggable provider (CNCF verdict, 2026-11-23).
44. **flagd-style backend: flag definitions as JSON/YAML in Git**,
    hot-reloading, reviewed like code, no SaaS (CNCF verdict). Hosting
    assumption superseded — see C10.
45. **OFREP remote evaluation** for clients that can't evaluate in-process
    (CNCF verdict).
46. **OTel semantic conventions for flag evaluations** — flag state appears in
    traces (CNCF verdict).
47. **Gradual rollout + kill switches as operational tools**, called out for
    mcpx and id first (CNCF verdict).
48. **Deploy-level percentage staging** (exists today) as the coarse canary
    beneath runtime flags.

### Build / enrollment

49. **Everything built by Nix** — service, Worker bundle, container image, VM
    image are flake outputs; a Dockerfile or an install-at-deploy-time is a
    bug (2026-11-04 design §1). (The directive's scratch-Dockerfile run mode is
    a _host_ for the fleet binary, not a build path for units — §9.)
50. **Additive enrollment:** one new package + one registry row enrolls a unit;
    services migrate one at a time, each independently reversible (2026-11-04
    design; services.nix; workers.json).
51. **Remote build/test discipline:** builds and tests run in Actions /
    dispatched runners with receipts naming source tree, command, image
    digest, runner class (fleet book research chapter).

---

## 5. Conflicts & supersessions — prior rulings vs the 2026-12-14 directive

The directive's fixed points for this comparison: **repo version bumps on EVERY
deploy** (full/latest deploy = minor, any other deploy = patch, major stays 0);
**per-unit version bumps for every changed deploy/app/library**; **git tags are
the system of record**; **all deploys via the fleet binary** (`fleet build` /
`fleet deploy <unit>` / `fleet pre-release` / `fleet release`), OpenTofu inside
Fleet; nearly fully automatic from GitHub Actions with ≤2 repo secrets.

| #   | Conflict                                                    | Prior ruling                                                                                                                                                                                                                                                                                   | Directive                                                                                                                                                                          | Verdict                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                      |
| --- | ----------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| C1  | **When repo tags are cut**                                  | Repo tag only **at a release point** — a deliberate invocation; "not every commit, not every deploy" (#5790 rule 4; #11177 §5).                                                                                                                                                                | Repo version bumps and tags on **every deploy**.                                                                                                                                   | **SUPERSEDES** the #5790/#11177 trigger. The repo tag and its annotation survive; the cadence changes from release points to every deploy.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                   |
| C2  | **Repo version shape**                                      | `repo/v<YYYYMMDD>.<minor>.<patch>` — **the date is the major segment**; minor/patch may reset on a new date (#5790; #11177 §5).                                                                                                                                                                | Semver with **major pinned at 0**: `0.<minor>.<patch>`, full deploy bumps minor, other deploy bumps patch.                                                                         | **SUPERSEDES** the shape. The date is not lost — the directive already overloads build metadata with datetime, which is where it belongs under the new shape.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                |
| C3  | **Deliberateness of releases**                              | A tag is a claim ("this commit was tested together") made by an **accountable, deliberate invocation** — never a merge or deploy side-effect; **CI never creates tags** (#11177 §§1–2). Same posture in mcpx decision 0005: automatic tag-push publishing disabled by the owner 2026-11-13.    | **Nearly fully automatic from GitHub Actions; every deploy tags and releases.**                                                                                                    | **SUPERSEDES** #11177 §2's trigger rule and the mcpx owner preference — the deepest posture change in the programme. The reconciliation that keeps the old ruling's _intent_: the attestation machinery (gate verdict in the tag message, ledger, refusal) is exactly what makes an automated claim honest. Keep the attestation; drop the deliberateness requirement. This is said explicitly here, not silently.                                                                                                                                                                                                                                                                                                           |
| C4  | **When unit tags are cut / who picks the bump**             | A unit tag is cut only when that unit is **released**; the operator states feature-vs-fix and the tool computes exactly the next minor or patch and **refuses anything else** (#11177 §§2–3).                                                                                                  | **Every changed unit bumps on every deploy**, automatically.                                                                                                                       | **SUPERSEDES** the release-only trigger and the operator-stated bump. Bump kind must become change-derived (or defaulted) under the new algebra (§6); the "refuse a version that is not exactly next" rule is reworked so automatic bumps remain refuse-able when wrong.                                                                                                                                                                                                                                                                                                                                                                                                                                                     |
| C5  | **The prerelease/release boundary**                         | Main deploys are **prereleases only**; a `-dev` artifact is never presented as, or promoted to, a release; deploying from main never makes it a release (#5790 point 2; #11177 §6).                                                                                                            | Every deploy creates tags **and a release**; apps update to **latest** by default; the flow is pre-release → release → mark latest.                                                | **PARTIALLY SUPERSEDES.** The hard "main deploys are never releases" rule falls for deploys run through the new pipeline (they mint real versions). What survives: the `-dev` derivation grammar for non-deploy builds, and the pre-release → release → latest staging, which is the directive's own shape. "Release" is redefined as a pipeline stage, not a human ceremony (§2).                                                                                                                                                                                                                                                                                                                                           |
| C6  | **Who the deploy actor is**                                 | The actor is **`pkgs/deploy/deploy.py`** (Python); #11177 explicitly extended it "rather than growing a second release actor" — one actor for deploy + release identity (#5766, #11177 §2).                                                                                                    | **Everything through the fleet binary**; `fleet deploy <unit>` ensures the SHA is pushed, picks the config, and runs even OpenTofu internally.                                     | **SUPERSEDES the placement, keeps the principle.** The one-actor rule argues for **porting** deploy.py's registry/generations/ledger/attestation/refusal into the fleet binary (deploy.py retires or becomes a thin shim over it) — never a parallel second implementation. Decision recorded in §7.                                                                                                                                                                                                                                                                                                                                                                                                                         |
| C7  | **Worker deploy entry points**                              | `just deploy-<name>` → `nix run .#<name>-deploy` → `cf` CLI (#1828), and the shared Actions workflow + wrangler (CF-1).                                                                                                                                                                        | All deploys via the fleet binary; the Action only boots fleet (compile / artifact pull / pinned download).                                                                         | **SUPERSEDES the entry points; the mechanics carry over.** The versions flow (upload ≠ deploy, 0% staging, exact-commit `/version` gate, promote/restore) becomes the implementation _inside_ `fleet deploy`'s cloudflare class (§7). The just/nix-run path remains the sanctioned manual precursor the directive allows, importable into the standard deploy.                                                                                                                                                                                                                                                                                                                                                               |
| C8  | **Fleet binary's own distribution**                         | `fleet-static-<sha7>` GitHub prereleases + a **hand-moved** bootstrap pin (fleet book).                                                                                                                                                                                                        | Every deploy tags/releases under the version scheme; apps update to latest by default with opt-out.                                                                                | **SUPERSEDES** the sha-tag scheme and the manual pin move: fleet becomes a normal unit (`fleet/vX.Y.Z` + repo version) and the bootstrap consumes latest, keeping the pin's sha256 verification discipline.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                  |
| C9  | **PM data home (reconciliation, not supersession)**         | #9079 **rejected D1** for PM board data (tenant Turso DBs; a D1 copy is "a divergence factory").                                                                                                                                                                                               | The directive names no database.                                                                                                                                                   | **No directive conflict — but a live inconsistency to reconcile:** the already-hosted doors (queue, decisions) run on D1 (`fleet-queue`, `fleet-dispatch-jobs`) in production today. This design scopes the #9079 ruling explicitly: **board data ≠ door data.** Board/content data lives in tenant Turso DBs per #9079; door/operational data (queue, dispatch jobs, decisions feed transport) may live in D1 where it already does, because doors are transport surfaces over the record, not a second copy of board content. Any future move of a door's store follows the same rule: one store of record per data kind, named in the registry. The PM app issue (#25910) records this scoping as its data-home decision. |
| C10 | **flagd hosting assumption**                                | The CNCF verdict's backend half assumes **flagd as a daemon** (or in-process evaluator) in a k8s/daemon context, definitions in Git.                                                                                                                                                           | Flags **must run on Cloudflare**; no laptop except temporary first setup.                                                                                                          | **PARTIALLY SUPERSEDES** the research verdict: the adopt-the-API half (OpenFeature) survives intact; the backend half is re-decided for Workers in §9 (in-process evaluation over definitions in Git, synced to KV/R2, with an OFREP endpoint on a Worker).                                                                                                                                                                                                                                                                                                                                                                                                                                                                  |
| C11 | **Retained without conflict (the directive extends #5790)** | 0.x discipline + start at 0.1.0 (#5790 point 3); per-app prefixed tags; unique short names; attestation, ledger, refusal, grandfathering (#11177 §§3–7); derived versions (#8566); generations + repoint rollback (#5766); doors-not-rewrite + Cloudflare-as-record (#9078, PM platform core). | "Major stays 0" **agrees** with the 0.x ruling; per-unit prefixed tags are generalized from apps to deploys/apps/libraries/binaries; tags-as-record extends attestation's premise. | **No conflict.** These are carried-forward rulings (§4) and are not re-litigated.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                            |
| C12 | **Tag form (`v` vs bare)**                                  | The ratified scheme is **`v`-form everywhere**: `<app>/vX.Y.Z`, `repo/v…`, `git-<sha12>`, `gha-<sha12>`, `fleet-static-<sha7>`.                                                                                                                                                                | Drew left the form open pending the tag-convention analysis, suspecting `v` is safer.                                                                                              | **No conflict; decided by the analysis (§6): `v`-form, single convention, no dual-tagging.** Bare semver has zero usage in 650 observed tags; `v`-semver is the overwhelming incumbent (612/650); live derivation code reads only the unit-prefixed `v` form.                                                                                                                                                                                                                                                                                                                                                                                                                                                                |

---

## 6. Version algebra and tag convention (normative summary)

The full normative spec is series item 4 (#25899); this section fixes the decisions
that spec elaborates. Property-test oracles are named per rule in the spec.

### 6.1 Tag convention — decided

**Single convention, no dual-tagging:**

- **Per-unit (app / library / binary / deployment): `<unit>/vX.Y.Z`** — exactly the
  ratified #5790 form. It is the only form the existing version-derivation code reads
  (`derived_version.rs` matches `<app>/v*`), it namespaces units in a monorepo so one
  repo carries dozens of independent version lines without collisions, and the `/`
  keeps the tag list groupable by prefix (`git tag -l '<unit>/*'`,
  `git describe --match`).
- **Repo-level: `repo/vX.Y.Z`** — the repo is one more unit named `repo`, so one
  parser and one rule cover everything. This supersedes #5790's date-major repo tag
  (C2).
- **Every tag carries the `v`.** Evidence (2026-12-14 tag census): bare semver count
  across the two completed censuses is **0 of 650 tags**; `v`-semver is 612 of 650;
  GitHub Releases are unused as a version record. The `v` also removes the
  SHA-ambiguity class for metadata-rich forms (a leading all-hex segment in a bare
  tag is sniffable as a SHA; `<unit>/v…` never is). Ecosystem tooling (Go modules,
  goreleaser, npm, GitHub release suggestions) overwhelmingly expects `v`-prefixed
  tags.
- **No dual-tagging** (bare + `v` for the same version): two names for one release
  invites drift about which is canonical and buys nothing — no observed tool in the
  estate consumes bare-semver tags.
- **Version files stay bare semver** (Cargo.toml `version = "0.1.0"` etc.) — that is
  where bare form is required, and it is independent of tag spelling.
- **Prerelease/build metadata rides in the semver suffix**
  (`<unit>/v0.3.0-dev.12+branch.sha.actor.datetime` style), keeping the clean
  `<unit>/vX.Y.Z` form reserved for attested releases — consistent with
  `derived_version.rs`'s existing rejection of suffixed tags in the clean slot and
  its `0.1.0-dev+g<rev>` prerelease derivation.

### 6.2 Repo version algebra

- Repo version is `0.<minor>.<patch>`, major pinned at 0 (C2, C11).
- **Every deploy bumps the repo version.** A full deploy (marked latest; deploys
  everything except built-in exclusions) bumps **minor** and resets patch. Any other
  deploy bumps **patch**.
- The repo tag for a deploy is `repo/v0.<minor>.<patch>` at the deployed commit,
  annotated with the list of unit tags cut by the same deploy (§4 item 5, cadence
  per C1).
- Deployments marked latest carry the repo version; auto-latest has an opt-out.

### 6.3 Unit version algebra

- Each **changed** unit in a deploy gets its own bump and its own tag at the **same
  commit** as the repo tag for that deploy.
- Bump kind is change-derived (or defaulted) under the spec (#25899), replacing the
  operator-stated bump of #11177 (C4): feature-class change → minor, fix-class →
  patch, within the 0.x discipline (§4 item 3). The refusal rule is reworked so an
  automatic bump that is not exactly-next (gap, collision, tag taken by a different
  commit) still fails closed (§4 item 9).
- Unchanged units are not re-tagged by a deploy.

### 6.4 Build metadata and per-ref build counters

- Prerelease/build metadata is overloaded with: branch/ref, source SHA, actor,
  datetime, and (in Actions) workflow id + attempt.
- **Feature-branch deploys increment a build counter** carried in that metadata.
  The counter increments when intervening deploys have occurred; redeploying the
  identical unit with **no** intervening deploy does **not** increment it.
  Intervening unrelated deploys raise the repo patch and the build counters.
- The derivation grammar of §4 item 4 (single `+` build-metadata section, branch
  slug dot-joined) is the carrier; the spec (#25899) fixes the exact field order
  and the counter's persistence (read from existing tags/ledger, never from local
  mutable state alone).

### 6.5 Attestation, ledger, refusal under automation

- Every tag cut by the pipeline carries the `release-attestation:v1` block (§4
  item 7) — under automation the attestation is what makes the claim honest (C3).
- The release ledger (§4 item 8) mirrors attestations; tag wins on disagreement,
  disagreement is reported.
- `fleet deploy` refuses a release-claiming deploy whose artifact lacks an
  attested tag at its source commit (§4 item 9).

---

## 7. The fleet binary as the one deploy actor

**Decision (C6):** deploy.py's engine is **ported** into the fleet binary. One
actor, per the standing one-actor principle; deploy.py retires or becomes a thin
shim over `fleet deploy` for the transition. No parallel second implementation.

### 7.1 Verbs

- **`fleet build`** (series #25901): run in a unit directory; builds the unit,
  tags a unique local build version, marks dirty state. A dirty tree (or dirty
  deploy directory) fails the build unless `--commit` or `--dirty` is passed.
- **`fleet deploy <unit>`** (series #25902 host classes, #25903 Cloudflare
  class): ensures the current SHA is pushed to GitHub, selects the unit's
  configuration from the registry, deploys, and performs the version/tag side
  effects of §6. Every OpenTofu deploy runs inside Fleet — `fleet deploy
widget` runs the unit's OpenTofu root itself; there is no tofu invocation
  outside Fleet in the standard path.
- **`fleet pre-release` / `fleet release`** (series #25904): pre-release mints
  the prerelease version on any deploy; `fleet release` promotes a prerelease
  repo version to a release and marks latest (opt-out exists), or with the
  one-go flag runs pre-release then release from the current SHA. Attestation
  and ledger per §6.5.

### 7.2 What ports from deploy.py

Target registry (services.nix definitions, validated at invocation), per-target
append-only generation logs, the releases ledger, attestation compose/parse,
the refusal checks, generation/profile mechanics (§4 items 17–20), and
`deploy status` semantics — status reads what a target runs from the deployed
binary's own version line (§4 item 13).

### 7.3 Host classes (systemd + sandbox)

Per §4 items 17–20: per-service Nix profile, `current` link as the only
ExecStart target, build → install generation → write unit → reload → restart
only that unit → health check → flip back on failure; rollback = repoint at
the previous distinct generation, never a rebuild; sandbox class keeps
profiles under persistent home and `fleet deploy restore` re-links units after
a host recycle.

### 7.4 Cloudflare class + OpenTofu inside Fleet

The versions flow (§4 items 21–23) becomes the implementation inside
`fleet deploy`'s cloudflare class: upload ≠ deploy; version tagged with the
full SHA in the message; `?deployable=true` pre-check; **0% candidate staging**
with the exact-commit `/version` override gate before promotion to 100%;
post-promotion normal-route verification; restore the previous version on
failure; the named bootstrap exception for a first-ever deploy. IaC-managed
units (zones, R2, D1, Access, Pages) deploy through the unit's OpenTofu root,
executed by Fleet (§7.1). The pipeline writes the registry back (§4 item 25),
race-safe. Teardown stays a separate reviewed manual operation (§4 item 28).

### 7.5 Fleet's own release

Fleet is a normal unit (C8): `fleet/vX.Y.Z` + the repo version replace the
`fleet-static-<sha7>` scheme; the bootstrap pin consumes **latest** with the
sha256 verification discipline retained; `publish-fleet.sh` retires into
`fleet release` (series #25908).

---

## 8. The two apps

### 8.1 PM — the unified hosted platform (series #25910)

- fleet-hosted, pm-dispatch-hosted, drive-door, id-explorer, pm-notify, and
  decision-events fold into **one Worker by doors** (§4 item 30), one hostname,
  route modules over one data model and one auth seam.
- PM carries: fleet/development management screens, the hosted solution's
  admin-ID tasks, deploy/release screens (units, generations, versions, tags,
  ledger — read from the record, §6), flag inspection (§9), and the "outside"
  (registrar/DNS, Cloudflare, GitHub, GCP surfaces the census enumerates).
- Platform rules applied: Cloudflare is the system of record for managing;
  machines are capability providers (§4 item 31); tenancy planes and the
  writer-of-record lease + fencing epoch (§4 items 32, 34); hosted collector on
  Cron Triggers (§4 item 35); SSO through the #9077 seam (§4 item 37) —
  including settling pkgs/id-as-OIDC-provider vs a separate minimal issuer,
  which #9077 left open; one intake (§4 item 39); roadmaps from where they
  live (§4 item 40).
- Data home per the C9 scoping: board data in tenant Turso DBs; door data in
  D1 where it already lives; one store of record per data kind, named in the
  registry.

### 8.2 ID — in-app admin surface (series #25911)

- In-app admin for ID's own domain: graph management, enable/disable settings,
  favorites, block / redact / remove, retention changes on apps and ID objects.
- Flag inspection appropriate to ID's role (§9); gradual rollout + kill
  switches land in id (and mcpx) first (§4 item 47).
- SSO via the same #9077 seam as PM; the ID app's release versioning is the
  ordinary unit scheme (§6) and is distinct from its wire versions (§2).
- Push unification (series #25913, executing #14084 S1–S5) is built on the
  unified platform: one registry, one sender owning one VAPID pair, one
  preference surface, the app as a first-class endpoint (§4 item 41).

---

## 9. Feature flags on Cloudflare (series #25909)

**Decision (executing C10):**

- **API: OpenFeature, adopted as-is** in our code — one evaluation API
  everywhere, backend behind a pluggable provider (§4 item 43). The CNCF
  verdict's API half survives intact.
- **Backend: re-decided for Workers.** flagd-as-daemon does not run on
  Cloudflare. The backend is: flag definitions as JSON/YAML **in Git**
  (reviewed like code, §4 item 44), synced to a Cloudflare-held copy (KV/R2)
  that Workers read; evaluation is **in-process** in the Worker/app via the
  OpenFeature provider, plus an **OFREP endpoint** on a Worker for clients
  that can't evaluate in-process (§4 item 45). No laptop in the path beyond
  temporary first setup.
- **Rollouts:** canary / alpha / beta / prerelease / test / percentage
  targeting are flag configuration, inspectable from both apps (PM full
  inspection + audit; ID inspection appropriate to its role). Deploy-level
  percentage staging (§4 item 48) remains the coarse canary beneath runtime
  flags.
- **Telemetry:** flag evaluations carry OTel semantic conventions — flag state
  shows up in traces (§4 item 46). Every flag change is audited (actor,
  datetime, before/after) and the audit lands in the data pipeline (§10).
- If the OpenFeature provider surface proves lacking for this backend, the
  fallback order is: improve it, pick a better library, or roll our own —
  with the reasoning recorded on #25909.

---

## 10. Data pipeline: R2 first, Drive archive (series #25912)

- Every system's data lands in **R2 by default** and archives into **Drive**.
- Wired first: the deploy/release ledgers (§6.5), the flag-change audit (§9),
  and PM/ID data (§8). The registry names, per data kind, its store of record
  (per the C9 scoping) and its archive target.
- Nothing in this pipeline deletes: archive is a copy; retention changes are
  ID/PM admin actions (§8.2), not pipeline side effects.

---

## 11. Enrollment and the backport sweep

### 11.1 Nix flake unit contract (series #25906)

- One flake template/contract for library / app / binary / deploy units;
  enrollment is additive — one new package + one registry row (§4 item 50) —
  with auto-discovery into the registry on creation.
- "Deploy everything" runs every deploy derivation (`nix run` of the
  equivalently named flake app); exclusions are built into the derivation,
  never environment variables.
- The system also runs from a scratch Dockerfile/Nix environment with the
  1–2 secrets plus a few env vars (datetime, workflow id + attempt, actor) —
  that environment hosts the fleet binary; units are still Nix-built (§4
  item 49).
- Dogfood order: fleet itself first, then Workers in U6 order.

### 11.2 Backport sweep (series #25907)

Every live uncontrolled deploy comes under `fleet deploy` — **import existing
state, never destroy/recreate.** Order: the U6 recorded order first
(d1-gateway → message-bridge → automatic triggers per Worker → protected
upload/promote migrations → fleet-git-rehost reconcile + Atlas-owned path),
then the census list (§3): the remaining Workers with no deploy workflow, the
7 custom domains, the security.cab authority reconciliation, the D1 databases,
the R2 buckets, KV/DO namespaces, Access, Pages, the Turso fleet-queue
retirement question, Porkbun DNS beyond the shrinking `infra/dns` root,
GitHub Pages settings, GCP's console-only identity plane (recorded in the
registry even where no deploy applies), and the laptop services still on
NixOS-switch/hand units from the 2026-11-04 census.

### 11.3 Actions bootstrap (series #25905)

- The Action only boots fleet, one of three ways: compile the current ref's
  fleet / pull the ref's binary from the artifact store / download a pinned
  fleet version.
- Repo secrets: at most the 1Password + Bitwarden access pair; everything
  else is fetched by fleet itself, by name (§4 item 24).
- The deploy-everything derivation is a workflow over §11.1; the CI host is
  replaceable (the process is portable — anything that can push a tag can run
  a release).

---

## 12. The deploy law (series #25914)

When the verbs land, the fleet book chapters (release-and-rollout,
brokers-builds-releases), AGENTS.md, and the agent skills are updated so every
agent route deploys only via the fleet verbs. The superseded records — the
#11177 design record, the #1828 Cloudflare standard, the CF-1 workflow docs —
get pointer lines to this design of record. They are not rewritten; dated
records stand (§5 is the reconciliation).

---

## 13. The dependency-ordered series (as filed on epic #25896)

| Series # | Issue         | Scope                                                                                                         | Depends on          |
| -------- | ------------- | ------------------------------------------------------------------------------------------------------------- | ------------------- |
| 1        | #25896 (epic) | Programme tracker: this design, dependency order, census, status cadence (30–180 min reports).                | —                   |
| 2        | #25897        | **This design of record.**                                                                                    | 1                   |
| 3        | #25898        | Census: every deployed thing across six planes, one registry, classified controlled / uncontrolled / unknown. | 1 (parallel with 2) |
| 4        | #25899        | Version algebra spec (normative form of §6, oracles named).                                                   | 2                   |
| 5        | #25900        | fleet version core: derivation v2 with property tests against the spec.                                       | 4                   |
| 6        | #25901        | `fleet build` with dirty discipline.                                                                          | 5                   |
| 7        | #25902        | Deploy engine port into the fleet binary (host classes).                                                      | 5                   |
| 8        | #25903        | `fleet deploy` Cloudflare class + OpenTofu inside Fleet.                                                      | 7                   |
| 9        | #25904        | `fleet pre-release` + `fleet release`.                                                                        | 7, 8                |
| 10       | #25905        | Actions bootstrap: three ways to obtain fleet, ≤2 repo secrets.                                               | 6, 8, 9             |
| 11       | #25906        | Nix flake unit contract + auto-discovery enrollment.                                                          | 7, 10               |
| 12       | #25907        | Backport sweep: every live uncontrolled deploy under `fleet deploy` (import, no destroy/recreate).            | 8, 11               |
| 13       | #25908        | Fleet binary self-release on the new system.                                                                  | 9, 10               |
| 14       | #25909        | Feature-flag service on Cloudflare (OpenFeature; §9).                                                         | 2                   |
| 15       | #25910        | PM app: the unified hosted platform (§8.1, incl. the C9 scoping).                                             | 8, 14               |
| 16       | #25911        | ID app: in-app admin surface (§8.2).                                                                          | 15, 14              |
| 17       | #25912        | Data pipeline default: R2 first, Drive archive (§10).                                                         | 15                  |
| 18       | #25913        | Push unification build (#14084 S1–S5) on the unified platform.                                                | 15                  |
| 19       | #25914        | The deploy law: book + agent instructions; pointer lines on superseded records.                               | 9, 12               |

Status reports go to Drew every 30–180 minutes and on major progress or
blockers until the series is done.

---

## 14. Acceptance criteria for this record

- [x] Superset of all prior useful features from #5790, #11177 / PR #13302,
      #13306, the 2026-11-04 interim policy, CF-1 #14866, and #9078 — §4,
      items 1–51, deduplicated, each with its source.
- [x] Supersessions C1–C12 marked explicitly, including the C3 reconciliation
      (attestation kept, deliberateness dropped) and the C9 data-home scoping
      (board data ≠ door data) — §5.
- [x] Terminology disambiguation: release tags vs ID graph tags vs wire
      versions — §2.
- [x] Tag convention decided with its evidence: single convention
      `<unit>/vX.Y.Z`, repo as unit `repo/vX.Y.Z`, version files keep bare
      semver, no dual-tagging — §6.1.
- [x] Census state and the backport order recorded — §3, §11.2.
- [x] The filed series mapped to the design sections it implements — §13.

Open questions carried by the series (not blockers for this record): the
#9077 OIDC-provider question (settled in #25910); the Turso fleet-queue
retirement fact (settled in #25898); per-rule property-test oracles for the
algebra (written in #25899).
