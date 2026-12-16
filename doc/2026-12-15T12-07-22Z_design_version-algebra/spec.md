# Version algebra — normative spec

- **Status:** normative spec for implementation. Series item 4 of the unified
  PM/ID + fleet deploy programme (epic #25896); this document is the deliverable
  of #25899 and the direct input to #25900 (fleet version core).
- **Decided input:** the design of record,
  `doc/2026-12-15T08-58-05Z_design_unified-deploy-pmid/design.md`, §6 (version
  algebra and tag convention) and §4 items 1–14 (carried-forward rulings), with
  supersessions C1–C12 as marked there. This spec **elaborates** those
  decisions; it does not re-decide them. Where the design record was silent or
  ambiguous, this spec makes a call — every such call is collected in §13 with
  its reasoning, and is marked inline with **[CALL]**.
- **Prior art formalized:** #5790 (Drew's 2026-11-06 versioning rulings),
  #11177 / PR #13302 (release workflow), #13306 (the `deploy release` verb),
  #8566 (git-describe derivation grammar), the 2026-11-04 interim policy.
- **Normative language:** MUST / MUST NOT are requirements; SHOULD is a
  recommendation a deviation from which must be recorded; MAY is an option.
  Every numbered rule carries an **Oracle** line naming the property test that
  #25900 implements against it. An implementation that violates a rule whose
  oracle passes is a spec bug; an implementation that passes a rule whose
  oracle fails is a test bug. Both are filed, neither is silently adjusted.

---

## 1. Scope

This algebra governs one git repository (the monorepo) and every unit
enrolled in it. It defines:

1. the three version domains (repo, unit, build/feature) and their value sets;
2. the tag grammar that encodes versions as git tags — tags are the system of
   record; everything else (ledger, version files, GitHub Releases) is a
   mirror or a carrier;
3. the bump functions: how a deploy maps the current record to the next set of
   versions and tags;
4. ordering and comparison within each domain;
5. the prerelease / build-metadata schema, including the per-ref build
   counter and its persistence;
6. the fail-closed refusals that keep automatic bumps honest.

Out of scope: the deploy engine's host mechanics (series #25902, #25903), the
flag system, wire versions of the ID protocol, and ID graph tags (design
record §2 — release machinery never reads or writes those).

## 2. Definitions

- **Unit** — anything independently versioned and deployable: a deployment,
  an app, a library, or a binary, enrolled in the unit registry under a
  unique short name. The repository itself is a unit named `repo`.
- **Unit name** — the registry name of a unit: lowercase ASCII letters,
  digits, and hyphens; MUST NOT begin or end with a hyphen; MUST be unique
  across the estate; immutable once any tag exists under it (§11.4).
- **Line** — the sequence of versions of one unit, identified by the unit
  name. Lines are independent: no rule relates versions across lines except
  the same-commit rule (R-BUMP-6).
- **Clean version** — a version `0.<minor>.<patch>` with no prerelease or
  build-metadata suffix. Clean versions are the only versions a release may
  carry.
- **Prerelease version** — a clean-version core plus a prerelease suffix
  (§7). Prerelease versions are minted by deploys (as the pre-release
  stage, §7.2) and derived for builds (§7.4); they are never marked
  latest and never satisfy a release claim.
- **Deploy** — one run of `fleet deploy` (or the equivalent Actions pipeline)
  against one or more units, at one commit. Deploy kinds are defined in §6.1.
- **Release** — a pipeline stage: a version promoted by `fleet release` and,
  unless opted out, marked latest. A release is identified by its clean tags.
- **Minted version** — a version computed by the bump functions of §5 and
  recorded by cutting a tag. **Derived version** — a version computed
  descriptively from git history (git-describe grammar, §7.4) for a commit
  that has not been deployed; derived versions are never tagged by the
  derivation itself.
- **Change class** — the classification of a unit's change since its last
  clean tag: `feature` or `fix` (§5.3).
- **Ledger** — the append-only JSONL release ledger (design §4 item 8)
  mirroring tag attestations. On any disagreement between ledger and tags,
  **the tag wins** and the disagreement is reported.

## 3. Version domains

| Domain              | Value set                                                                                          | Recorded as                                                                                   | Ordered by |
| ------------------- | -------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------- | ---------- |
| **Repo**            | clean `0.<minor>.<patch>`; prerelease per §7                                                       | tags `repo/v…`                                                                                | §8.1       |
| **Unit**            | clean `0.<minor>.<patch>`; prerelease per §7                                                       | tags `<unit>/v…`                                                                              | §8.1       |
| **Build / feature** | prerelease versions only (a core from the repo or a unit domain, plus prerelease + build metadata) | tags `<unit>/v…-dev.…+…` cut by a deploy or a pre-release; otherwise untagged derived strings | §8.2       |

Rules:

- **R-DOM-1.** The major segment of every clean version in every domain is
  `0`. No rule in this algebra can produce a major other than `0`; a
  computation that would is a refusal (§11), not a result. Major leaves `0`
  only under a separate 1.0 decision outside this spec.
  _Oracle: `major-pinned-zero` — for all generated version values, major = 0._
- **R-DOM-2.** Version **files** (e.g. `Cargo.toml` `version = "0.1.0"`) hold
  bare semver without the `v` and without the unit prefix. Tag spelling and
  file spelling are independent; neither is derived from the other by string
  surgery at read time — the version core (§5) computes both from the line
  state.
  _Oracle: `version-file-bare` — every version file written by the tooling
  parses as bare semver and equals the clean version of the tag cut in the
  same commit, for units that carry a version file._
- **R-DOM-3.** There is exactly one tag form per version (no dual-tagging).
  A bare-semver tag or an unprefixed `vX.Y.Z` tag is never a release record;
  tooling MUST ignore such tags for version computation (estate history
  contains them; they are not grandfathered into lines, §11.5).
  _Oracle: `single-tag-form` — version computation over a tag set containing
  bare and unprefixed decoys returns the same result as over the conforming
  subset._

## 4. Tag grammar

Tags are the system of record. A tag is a **release tag** iff it matches
this grammar in full; anything else is not a release tag and MUST be ignored
by version computation (R-DOM-3).

```ebnf
tag          = unit-name , "/v" , version-core , [ prerelease ] , [ build-meta ] ;
unit-name    = "repo" | registered-unit-name ;
version-core = "0" , "." , minor , "." , patch ;
minor        = nat ;
patch        = nat ;
nat          = "0" | digit-nonzero , { digit } ;        (* no leading zeros *)
prerelease   = "-" , "dev" , "." , counter ;
counter      = nat ;                                    (* >= 1 when minted, §7.2 *)
build-meta   = "+" , meta-field , { "." , meta-field } ; (* field order fixed, §7.3 *)
```

Lexical rules:

- **R-TAG-1.** A **clean tag** is a tag with no prerelease and no build-meta:
  `<unit>/v0.<minor>.<patch>`. The clean form is reserved for attested
  releases; the existing derivation code's rejection of suffixed tags in the
  clean slot (design §6.1) is normative here.
  _Oracle: `clean-tag-shape` — a string is accepted as a clean tag iff it
  matches the grammar with both optional parts absent._
- **R-TAG-2.** Every release tag is an **annotated** tag carrying the
  `release-attestation:v1` block (design §4 item 7). A lightweight tag, or a
  tag whose attestation is unreadable, is not a release tag: an unreadable
  attestation is a nonexistent attestation (design §4 item 9).
  _Oracle: `attestation-required` — version computation over a tag set whose
  highest tag is unattested returns the highest **attested** version._
- **R-TAG-3.** Tags are **immutable**. Creating a tag whose name already
  exists pointing at the same commit is an idempotent no-op (success, no new
  record). Creating one whose name exists pointing at a different commit is
  a refusal (§11). No rule in this algebra moves or deletes a release tag;
  corrections are made by minting a new version, never by re-tagging.
  _Oracle: `tag-immutability` — for any tag name and two distinct commits,
  the second creation attempt refuses and the tag still points at the first
  commit._
- **R-TAG-4.** One commit MAY carry many release tags — normally it carries
  exactly the tag set of one deploy (R-BUMP-6). A commit is never required
  to carry a tag.
  _Oracle: `same-commit-tag-set` — after any deploy, all tags minted by that
  deploy resolve to the deploy's commit._

## 5. The bump functions

All bump computation is a pure function of (a) the current tag set of the
affected lines, (b) the ledger, and (c) the deploy's declared inputs
(kind, units, change classes). No local mutable state is an input (§7.5).

### 5.1 Notation

- `lastClean(u)` = the greatest clean version on unit `u`'s line among
  attested tags, or `⊥` if none exists.
- `bumpMinor(0.Y.Z) = 0.(Y+1).0`; `bumpPatch(0.Y.Z) = 0.Y.(Z+1)`.
- `next(u, class)` = if `lastClean(u) = ⊥` then `0.1.0`, else
  `bumpMinor` when `class = feature`, `bumpPatch` when `class = fix`.

### 5.2 Repo bump

- **R-BUMP-1 (repo).** Every deploy of kind `full` (§6.1) mints
  `repo/v<bumpMinor(lastClean(repo))>`; every other deploy from `main`
  mints `repo/v<bumpPatch(lastClean(repo))>`. If `lastClean(repo) = ⊥`,
  the first deploy of any kind mints `repo/v0.1.0` (initialization, not a
  bump) **[CALL — §13.1]**.
  _Oracle: `repo-bump-by-kind` — over random deploy sequences, each repo
  version equals the function above applied to its predecessor, and the
  repo line is strictly increasing (§8.1)._
- **R-BUMP-2 (feature deploys).** A deploy from a non-`main` ref mints **no
  clean tags at all** — neither repo nor unit. It mints prerelease tags
  only (§7.2), including a repo prerelease tag, so "the repo version
  updates on every deploy" holds in the prerelease domain while the clean
  repo line advances only on `main`, where the ancestry refusal (§11) can
  be honoured. **[CALL — §13.2]**
  _Oracle: `feature-deploy-no-clean-tags` — after any feature deploy, the
  clean tag set is unchanged and the prerelease tag set gained exactly the
  deploy's tags._

### 5.3 Change class

- **R-BUMP-3.** Each changed unit in a deploy has exactly one change class,
  determined by the first matching source, in this precedence order
  **[CALL — §13.3]**:
  1. an explicit class declared on the deploy invocation, validated by the
     exactly-next rule (R-BUMP-5);
  2. change metadata merged since the unit's last clean tag — PR labels or
     commit trailers in the unit's registry-declared vocabulary; if any
     merged change is `feature`, the class is `feature`, else `fix`;
  3. the default: `fix`.
     Under the 0.x discipline a breaking change is class `feature` (minor is
     the largest bump that exists while major is pinned).
     _Oracle: `class-precedence` — for constructed histories exercising each
     source, the computed class equals the highest-precedence source present._
- **R-BUMP-4 (unit bump).** Each **changed** unit in a deploy from `main`
  mints `<unit>/v<next(u, class)>` at the deploy commit. A unit is _changed_
  iff its enrolled content differs between its last clean tag's commit and
  the deploy commit, or the deploy explicitly includes it. Unchanged units
  are NOT re-tagged.
  _Oracle: `changed-units-only` — the unit tag set minted by a deploy is
  exactly the set of changed units, each at `next(u, class)`._

### 5.4 Exactly-next and the same-commit rule

- **R-BUMP-5 (exactly-next).** A minted clean version MUST be exactly
  `next(u, class)` computed from the tag set at the moment of minting. A
  requested version that skips, repeats, or reorders (gap, collision, tag
  taken by a different commit) refuses (§11). This is the reworked form of
  #11177's refusal rule (design C4): the bump is automatic, but a wrong
  bump still fails closed.
  _Oracle: `exactly-next` — no accepted mint produces a version other than
  `next(u, class)` over the tag set visible at mint time._
- **R-BUMP-6 (same commit).** All clean tags minted by one deploy — the
  repo tag and every changed unit's tag — point at the **same commit**,
  the deploy commit. The repo tag's attestation annotation lists every
  unit tag minted with it (design §4 item 5, cadence per C1).
  _Oracle: `same-commit-tag-set` (R-TAG-4)._
- **R-BUMP-7 (version files).** If a changed unit carries a version file,
  the deploy commit contains that file set to the unit's new clean version
  in bare form (R-DOM-2). Prerelease and feature builds never rewrite
  version files; their versions are derived or minted in tags only. On any
  disagreement between a version file and the line's tags, the tag wins.
  _Oracle: `version-file-mirrors-tag` — at any clean tag's commit, the
  unit's version file, if present, equals the tagged version._

## 6. Deploy kinds and their algebra

### 6.1 Kinds

| Kind           | Definition                                                                                                                                                                                              |
| -------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `full`         | Deploys every enrolled unit except units whose enrollment declares a built-in exclusion (exclusions live in the enrollment/derivation, never in environment variables). Marked latest unless opted out. |
| `standard`     | Deploys one or more named units from `main`.                                                                                                                                                            |
| `feature`      | Deploys one or more units from a non-`main` ref.                                                                                                                                                        |
| `hotfix`       | **[CALL — §13.4]** Not a distinct algebra kind: a hotfix is a `standard` deploy (usually local, via `fleet deploy`) whose changed units are class `fix`. It follows every `standard` rule.              |
| `unit-release` | `fleet release` promoting one unit's prerelease line without deploying other units; algebra-wise a `standard` deploy whose changed set is that one unit.                                                |

### 6.2 Effect table

Every cell is normative. "—" means the effect does not occur.

| Effect                                    | `full`                                                                                             | `standard` / `hotfix` / `unit-release`  | `feature`                                       |
| ----------------------------------------- | -------------------------------------------------------------------------------------------------- | --------------------------------------- | ----------------------------------------------- |
| Prerelease tags (pre-release stage, §7.2) | repo + every changed unit, core = the clean version minted by this deploy, line key refslug `main` | same                                    | repo + every deployed unit (§7.2); no promotion |
| Repo clean tag                            | `bumpMinor` (R-BUMP-1)                                                                             | `bumpPatch` (R-BUMP-1)                  | —                                               |
| Repo prerelease core                      | the minted repo clean version                                                                      | the minted repo clean version           | `bumpPatch(lastClean(repo))`                    |
| Unit clean tags                           | every changed unit, `next(u, class)`                                                               | every changed unit, `next(u, class)`    | —                                               |
| Unit prerelease tags                      | per the pre-release stage row                                                                      | per the pre-release stage row           | every deployed unit, §7.2                       |
| Marked latest                             | default yes, opt-out                                                                               | default yes, opt-out **[CALL — §13.5]** | never                                           |
| Version files                             | updated in deploy commit (R-BUMP-7)                                                                | same                                    | never                                           |
| Attestation + ledger                      | required (R-TAG-2)                                                                                 | required                                | required                                        |

- **R-KIND-1.** Kind is determined by the deploy's target set and ref, not
  by a label the operator asserts: a deploy whose target set is the full
  enrolled set (minus built-in exclusions) from `main` IS `full`, whether
  or not it was invoked as one; a deploy from a non-`main` ref IS
  `feature`. Misdeclared kind refuses (§11) rather than silently
  reclassifying.
  _Oracle: `kind-is-derived` — for random (ref, target-set) pairs, the
  applied bump rules are those of the derived kind._

## 7. Prerelease versions and build metadata

### 7.1 Shape

A prerelease version is `<core>-dev.<counter><build-meta>` where the core
is a clean version from the repo or a unit domain — specifically the
**next** clean version the line is building toward (§7.2) — and
`build-meta` follows §7.3. Prerelease versions sort after their core's
predecessor clean tag and before their own core's clean release (§8.2).

### 7.2 Minted prereleases (deploys and `fleet pre-release`)

- **R-PRE-1 (core).** For a deploy of unit `u` with change class `c`, the
  prerelease core is `next(u, c)` computed at deploy time. For the repo
  prerelease tag: on a `main` deploy the core is the repo clean version
  the same deploy mints (R-BUMP-1); on a feature deploy the core is
  `bumpPatch(lastClean(repo))` (or `0.1.0` if `lastClean(repo) = ⊥`).
  Every deploy mints its prerelease tags as its first stage
  (pre-release); a `main` deploy then promotes them within the same
  deploy (§7.6), and the prerelease tags stand — tags are immutable
  (R-TAG-3), promotion adds clean tags, it does not remove prerelease
  ones.
  _Oracle: `prerelease-core-is-next` — every minted prerelease's core
  equals the bump function over the clean tag set at mint time._
- **R-PRE-2 (build counter).** Fix a **line key** `(u, core, refslug)`
  (for the repo tag, `u = repo`). Let `prev` be the greatest counter among
  existing prerelease tags with that line key, or `0` if none. Let
  `intervening` be true iff at least one deploy of any unit, of any kind,
  was recorded (tag attestation or ledger entry, §9) after the deploy
  that minted the `prev` tag and before this deploy. Then:
  - if `prev = 0`: `counter = 1`;
  - else if `intervening`: `counter = prev + 1`;
  - else (`prev > 0`, no intervening deploy — an identical redeploy):
    `counter = prev`.
    **[CALL — §13.6]** on the increment being exactly 1 regardless of how
    many deploys intervened.
    _Oracle: `counter-rules` — over random interleavings of feature deploys
    and other deploys, counters follow the three cases exactly; in
    particular a redeploy with no intervening deploy never increments, and
    any intervening deploy causes exactly +1 at the next feature deploy._
- **R-PRE-3 (uniqueness).** No two distinct commits share a full prerelease
  version **string**: the `g<sha>` build-metadata field (§7.3) differs.
  Two mints of the same version at the same commit are the same deploy
  record (idempotent, R-TAG-3).
  _Oracle: `prerelease-string-unique` — distinct commits ⇒ distinct full
  strings, over random mint sequences._

### 7.3 Build metadata schema — field order is fixed

The build-metadata section is a single `+` section of dot-joined fields in
exactly this order **[CALL — §13.7]**:

```
+<branchslug>.g<sha>.<actor>.dt<datetime>[.run<runid>.a<attempt>][.dirty]
```

| #   | Field          | Form                                                                                              | Meaning                     |
| --- | -------------- | ------------------------------------------------------------------------------------------------- | --------------------------- |
| 1   | `branchslug`   | slug (§7.3.1) of the ref's short name; `main` for main                                            | the ref built/deployed from |
| 2   | `g<sha>`       | `g` + hex SHA of the commit; minted tags MUST carry the full 40-hex SHA; parsers MUST accept 7–40 | source commit               |
| 3   | `actor`        | slug of the actor identity (CI actor or local user)                                               | who ran it                  |
| 4   | `dt<datetime>` | `dt` + UTC `YYYYMMDDTHHMMSSZ` (basic ISO 8601, no separators)                                     | when it ran                 |
| 5   | `run<runid>`   | Actions only: `run` + workflow run id                                                             | CI provenance               |
| 6   | `a<attempt>`   | Actions only, immediately after field 5: `a` + run attempt number                                 | CI provenance               |
| 7   | `dirty`        | literal `dirty`, present only for dirty local builds (§7.4)                                       | uncommitted state marker    |

#### 7.3.1 Slug rule

`slug(s)`: lowercase `s`; replace every maximal run of characters outside
`[a-z0-9-]` with a single `-`; strip leading/trailing `-`; truncate to 39
characters and re-strip a trailing `-`. A slug MUST be non-empty; an input
that slugifies to empty refuses (§11). Examples: `feat/flags-ui` →
`feat-flags-ui`; `Drew` → `drew`; `agent-next/20` → `agent-next-20`.

- **R-META-1.** Parsers MUST reject a build-metadata section whose fields
  are out of order, duplicated, or (except fields 5–7) absent. Build
  metadata is **identity, not precedence**: it never affects ordering
  (§8.2).
  _Oracle: `metadata-field-order` — permutations of a valid metadata
  section are rejected; the canonical order round-trips through
  parse/serialize unchanged._

### 7.4 Derived versions and local builds (non-deploy)

- **R-PRE-4 (derivation, carried from #8566).** The derived version of a
  commit on `main` for unit `u` is
  `<bumpPatch(lastClean(u))>-dev.<n>+g<sha>` where `n` is the number of
  commits since `lastClean(u)`'s tag (git-describe count). This is a
  descriptive string for artifacts built outside a deploy; it is not
  minted, not tagged by derivation, and its `n` is **not** the §7.2 build
  counter — the two share the `dev.` carrier by design (design §6.4) and
  are distinguished by context: a `dev.` version with build metadata in
  §7.3 form is a minted prerelease; without it, a derived version.
  _Oracle: `derivation-shape` — derived strings match the #8566 grammar
  and never collide with the clean form._
- **R-PRE-5 (`fleet build`).** A local build tags a unique local build
  version: the derived version (§7.4), with `.dirty` appended to the
  build metadata iff the tree (or the unit's deploy directory) is dirty.
  A dirty build MUST NOT be deployed or released; `fleet build` on a
  dirty tree fails unless `--commit` or `--dirty` is passed (design §7.1).
  _Oracle: `dirty-never-deploys` — no deploy accepts an artifact whose
  version carries `.dirty`._

### 7.5 Counter persistence

- **R-PRE-6.** The build counter is computed from the existing tags and
  the ledger only — never from local mutable state alone (design §6.4).
  Concretely: `prev` comes from tags (R-PRE-2); `intervening` is decided
  from tag attestation timestamps / ledger order (§9). If neither source
  can be read, the deploy refuses (§11) rather than guessing a counter.
  _Oracle: `counter-from-record` — deleting all local state and
  recomputing from tags+ledger yields the same counter as the stateful
  computation._

### 7.6 Promotion (`fleet release`)

- **R-PRE-7.** `fleet release` accepts a minted prerelease repo version
  and promotes it: it mints, at the prerelease tag's commit, the clean
  repo tag equal to the prerelease's core and, for every unit prerelease
  minted by the same deploy (same commit; listed in the repo
  prerelease's attestation), the clean unit tag equal to that
  prerelease's core. Preconditions, all fail-closed (§11): the commit is
  reachable from `main`; every core is still exactly-next (R-BUMP-5) at
  release time; the gate is green for the exact commit. The one-go flag
  ("from the current SHA: complete prerelease, then immediately
  release") is exactly R-PRE-1's minting followed by this promotion at
  one commit, and its net clean tag set equals a direct deploy's.
  _Oracle: `promotion-mints-cores` — releasing a prerelease mints
  exactly its cores as clean tags at its commit, and refuses when any
  core is no longer exactly-next._

## 8. Ordering and comparison

### 8.1 Clean versions

- **R-ORD-1.** Within one line, clean versions compare by semver 2.0.0
  precedence restricted to the core: `0.Y.Z < 0.Y'.Z'` iff `(Y, Z)`
  precedes `(Y', Z')` lexicographically. Versions on different lines are
  **incomparable** — tooling MUST NOT order them against each other; the
  only cross-line facts are same-commit (R-BUMP-6) and ledger order (§9).
  _Oracle: `clean-order-is-lexicographic` — comparison agrees with
  lexicographic `(minor, patch)` order on random same-line pairs, and
  cross-line comparison is refused/undefined, never guessed._
- **R-ORD-2 (monotonicity).** Successive clean versions minted on a line
  strictly increase under R-ORD-1. The repo line's order is therefore
  exactly the order of `main` deploys.
  _Oracle: `repo-bump-by-kind` (R-BUMP-1) includes strict increase._

### 8.2 Prerelease versions

- **R-ORD-3.** For one line: a prerelease version sorts **after** the
  clean version preceding its core and **before** its own core's clean
  version: `0.Y.Z < 0.Y.(Z+1)-dev.k < 0.Y.(Z+1)` for all `k ≥ 1`.
  Prereleases with the same core compare by counter numerically
  (`dev.2 < dev.10`). Build metadata never affects precedence.
  _Oracle: `prerelease-sandwich` — for random cores and counters, the
  sandwich and numeric-counter orders hold._
- **R-ORD-4.** "Latest" is a property of a **release** (a marked pointer
  in the release carrier and the ledger), never a tag name and never a
  version comparison. The latest release's repo version is the version
  deployments marked latest carry (design §6.2). A prerelease version can
  never be latest.
  _Oracle: `latest-is-a-pointer` — marking/unmarking latest changes no
  tag and no version comparison result._

## 9. Attestation and ledger interplay

- **R-ATT-1.** Every minted tag — clean or prerelease — is annotated with
  the `release-attestation:v1` block (design §4 item 7): unit, version,
  commit, gate identity, one `run:` line per judged workflow (name, run
  id, success, head SHA), actor, tool + its derived version, UTC
  timestamp. The repo tag of a deploy additionally lists the unit tags
  minted with it (R-BUMP-6).
  _Oracle: `attestation-complete` — every minted tag's annotation parses
  and carries every required field._
- **R-ATT-2.** Every deploy appends exactly one ledger entry per minted
  tag, mirroring its attestation. Ledger order is the estate's deploy
  order and is the order R-PRE-2's `intervening` test reads (with tag
  attestation timestamps as the equivalent tag-side source). On
  disagreement, the tag wins and the disagreement is reported (design
  §4 item 8).
  _Oracle: `ledger-mirrors-tags` — the multiset of (unit, version, commit)
  in the ledger equals that of attested tags, modulo entries whose
  disagreement has been reported._

## 10. Concurrency and idempotence

- **R-CON-1 (tags are the commit point).** A deploy computes its tag set
  from the tag state it read, then publishes by pushing the tags. The
  push is the atomic commit point: if any tag push fails because the
  name now exists at a different commit, or a fresh read shows the
  computed version is no longer exactly-next (R-BUMP-5), the deploy
  aborts having minted nothing, re-reads the record, recomputes, and
  retries. Force-pushing a tag is forbidden in all paths.
  _Oracle: `concurrent-deploys-serialize` — two deploys racing on one
  line produce the same final tag set as some sequential order of the
  two, with no duplicate or skipped versions._
- **R-CON-2.** Two deploys of **different** units at the same commit are
  not in conflict over unit tags, but both bump the repo line; R-CON-1
  serializes them, so their repo tags land at successive repo versions,
  both pointing at commits chosen by their own deploys. A deploy's unit
  tags and repo tag always land together or not at all (the deploy
  re-mints the whole set on retry; partial publication is rolled forward
  by the retry, never left standing as a valid deploy record — a repo tag
  whose annotation lists unit tags that do not exist is a disagreement
  under R-ATT-2 and is reported).
  _Oracle: `deploy-tag-set-atomic` — after any interleaving, every repo
  tag's annotated unit-tag list resolves to existing tags at the same
  commit, or the disagreement has been reported._
- **R-CON-3 (idempotent redeploy).** Re-running a deploy with identical
  inputs (same commit, same units, same classes, no intervening deploy)
  mints no new tags and returns the existing tag set as its result. With
  an intervening deploy, a re-run is a new deploy and follows the normal
  bump rules.
  _Oracle: `redeploy-idempotent` — deploy; deploy again identically; the
  tag set after the second run equals the tag set after the first._

## 11. Refusals and edge cases

`fleet deploy` / `fleet release` / `fleet pre-release` MUST refuse, fail
closed, and mint nothing when any of these holds:

1. the deploy commit is not on `main`, for any operation that would mint
   a clean tag (design §4 item 9);
2. the gate is not green for the exact deploy commit (attestation cannot
   be honestly written);
3. a computed version is not exactly-next (R-BUMP-5), or a tag name is
   taken by a different commit (R-TAG-3);
4. a computed major is not `0` (R-DOM-1);
5. the kind derived from (ref, target set) contradicts the invoked kind
   (R-KIND-1);
6. the artifact to be released lacks an attested tag at its source
   commit, or self-reports a version different from its clean tag
   (design §4 items 9–10) — the release is recorded as failed, never
   quietly re-tagged;
7. the artifact's version carries `.dirty` (R-PRE-5);
8. the counter's sources (tags / ledger) cannot be read (R-PRE-6);
9. a slug input (§7.3.1) is empty after slugification;
10. a unit name in the deploy is not in the registry.

### 11.1 Retagged commits

A commit that already carries release tags may be deployed again only
under R-CON-3 / the normal bump rules (a new deploy mints new versions at
its own commit). There is no operation "move tag T to commit C". A bad
release is superseded by a new deploy minting the next versions; the bad
tags stand as history.

### 11.2 Unit-only releases

Releasing one unit (`unit-release`, §6.1) still bumps the repo line
(patch) and cuts the repo tag at the same commit as the unit tag — there
is no deploy so small that the repo record does not move (design C1).

### 11.3 First deploys

A unit with no clean tag starts at `0.1.0` regardless of class
(`next(u, ·)`, §5.1). A unit's first feature deploy before any clean tag
uses core `0.1.0` with counter rules from R-PRE-2.

### 11.4 Unit renames

Unit names are immutable once tagged (§2). Renaming a unit is a registry
operation that creates a **new** line starting at `0.1.0`, records the
succession in the registry, and freezes the old line (no new tags). Old
tags remain valid history of the old line.

### 11.5 Grandfathering

Tags cut under earlier pipelines in the ratified form stand as their
line's state (design §4 item 12): e.g. `mcpx/v0.1.0` is `lastClean(mcpx)`
and mcpx's next mint is computed from it. Non-conforming historical tags
(bare semver, `fleet-static-<sha>`, build-number series) are not lines
and are ignored per R-DOM-3; the units they belonged to start under
§11.3 unless a conforming tag exists. **[CALL — §13.8]**

## 12. Worked examples

Notation: state is the set of clean tags before the deploy; `→` shows
tags minted by the deploy. All tags in one deploy point at that deploy's
commit (R-BUMP-6) and carry attestations (R-ATT-1). For brevity the
examples list clean tags except in E3; every `main` deploy also mints
the §7.2 prerelease tags for the same cores on line key refslug `main`,
which stand after promotion (R-PRE-1).

### E1 — Full deploy

State: `repo/v0.3.2`, `pm/v0.5.1`, `id/v0.2.0`, `fleet/v0.7.3`.
A full deploy from `main` changes `pm` (feature) and `id` (fix);
`fleet` is unchanged.

→ `repo/v0.4.0` (minor, R-BUMP-1; annotation lists the two unit tags),
`pm/v0.6.0` (feature → minor), `id/v0.2.1` (fix → patch). No `fleet`
tag. Release marked latest (default; opt-out unused).

### E2 — Single-unit deploy

State: as after E1. A `standard` deploy of `pm` only, class `fix`.

→ `repo/v0.4.1` (patch), `pm/v0.6.1`. Nothing else.

### E3 — Feature deploy sequence (counter rules)

State: `repo/v0.4.1`, `pm/v0.6.1`. Branch `feat/flags-ui` changes `pm`,
class `feature`; line key `(pm, 0.7.0, feat-flags-ui)`.

1. First feature deploy at commit `c1`:
   → `pm/v0.7.0-dev.1+feat-flags-ui.g<sha(c1)>.drew.dt20261215T121500Z`,
   `repo/v0.4.2-dev.1+feat-flags-ui.g<sha(c1)>.drew.dt20261215T121500Z`.
   No clean tags (R-BUMP-2).
2. An unrelated `standard` deploy lands on `main` (repo → `v0.4.2`
   clean). This is an intervening deploy for the feature line.
3. Second feature deploy at commit `c2`:
   → `pm/v0.7.0-dev.2+feat-flags-ui.g<sha(c2)>.…` (counter +1, R-PRE-2),
   and `repo/v0.4.3-dev.1+feat-flags-ui.g<sha(c2)>.…`. The repo
   prerelease core has advanced past the intervening clean `0.4.2` to
   `0.4.3`, so this is the first mint on line key `(repo, 0.4.3,
feat-flags-ui)` and its counter is `1`. Counters are per line key:
   the unit counter and the repo counter are independent, and only the
   unit counter carries the "generation of the feature line" meaning.
4. Redeploy of the identical commit `c2` with no intervening deploy:
   mints nothing new (R-CON-3); the result is the step-3 tag set.
5. The branch merges to `main`; a `standard` deploy of `pm` (class
   `feature`) mints `pm/v0.7.0` clean (minor from `0.6.1`) and
   `repo/v0.4.3` clean (patch from the last clean repo version
   `0.4.2`). The clean `0.4.3` coincides with the prerelease core of
   step 3, as R-ORD-3 requires (`…-dev.k < 0.4.3`).

### E4 — Hotfix

State: `repo/v0.4.3`, `ledger-svc/v0.1.4`. A maintainer runs
`fleet deploy ledger-svc` locally from `main` for an urgent fix.

This is a `standard` deploy (§6.1): → `repo/v0.4.4`, `ledger-svc/v0.1.5`.
"Hotfix" changed the route (local, immediate), not the algebra.

### E5 — Unit-only release

State: `id` has prereleases toward `0.3.0` on `main`-merged work;
`repo/v0.4.4`, `id/v0.2.1`. `fleet release` promotes `id` alone.

→ `id/v0.3.0`, `repo/v0.4.5` (patch — §11.2), same commit, release
marked latest unless opted out.

### E6 — Concurrent deploys

Two `standard` deploys start from state `repo/v0.4.5`, both computing
`repo/v0.4.6`. The first tag push wins; the second deploy's push fails
on the taken name, it re-reads (repo last clean is now `0.4.6`),
recomputes `repo/v0.4.7` with its own unit bumps, and retries (R-CON-1).
Final state equals one of the two sequential orders; no version is
skipped or duplicated (oracle `concurrent-deploys-serialize`).

### E7 — Retag attempt

`pm/v0.6.1` exists at commit `c9`. A deploy asks to mint `pm/v0.6.1` at
`c10`. Refusal (§11 item 3). The correction path is a new deploy minting
`pm/v0.6.2` (and the repo patch) at `c10`; `c9`'s tag stands (§11.1).

## 13. Calls made where the design record was silent or ambiguous

Each call below is a decision of this spec, taken because the design
record fixes the outcome but not the mechanism, or leaves the point
open. #25900 implements them as written; changing one is a spec change,
not an implementation choice.

1. **§13.1 — Repo initialization.** The design fixes "first tag `0.1.0`"
   for units (§4 item 3) but does not say what the repo line does when
   the first-ever deploy is not full. Call: the first deploy of any kind
   mints `repo/v0.1.0`; bumps apply from the second deploy on. Reasoning:
   one initialization rule for every line keeps `next()` total without a
   virtual `0.0.0` tag, and a first deploy is definitionally the system's
   debut, not a minor-worthy increment over nothing.
2. **§13.2 — Feature deploys mint no clean tags.** The directive says the
   repo version updates on every deploy, but the carried-forward refusal
   (§4 item 9) bars clean tags for commits not on `main`, and feature
   commits are not on `main`. Call: a feature deploy updates the repo
   version in the prerelease domain only (a repo prerelease tag is
   minted), and the clean lines advance when the work lands on `main`.
   Reasoning: this is the only reading under which both the directive
   and the refusal hold simultaneously; it also matches C5's survival of
   the prerelease stage.
3. **§13.3 — Change-class sources and precedence.** C4 requires the bump
   kind to be "change-derived (or defaulted)" without naming the source.
   Call: the three-source precedence of R-BUMP-3 (explicit declaration →
   merged change metadata → default `fix`), with breaking = `feature`
   under 0.x. Reasoning: an explicit declaration is the only source that
   is always available (including local hotfixes); metadata covers the
   Actions path; defaulting to `fix` is the conservative direction —
   under-claiming a feature is corrected by the next deploy, while an
   unearned minor permanently inflates the line.
4. **§13.4 — Hotfix is not an algebra kind.** Drew's model names a hotfix
   path (local `fleet deploy`, epic text) but neither the directive nor
   the design gives it distinct version semantics. Call: hotfix =
   `standard` deploy with class `fix`. Reasoning: a fourth bump rule
   would need a distinguishing version effect, and none is wanted — the
   hotfix's special property is latency, not numbering.
5. **§13.5 — Latest defaults.** The design says full deploys are "marked
   latest" and that `fleet release` "marks latest (opt-out exists)", but
   does not state the default for a non-full `main` deploy. Call:
   auto-latest defaults ON for every `main` deploy's release (opt-out
   per deploy), never for feature prereleases. Reasoning: §7.1's
   release verb marks latest as its default action, and C5's "apps
   update to latest by default" only has content if patch releases also
   become latest; the full/standard distinction is already carried by
   the minor/patch bump.
6. **§13.6 — Counter increments by exactly 1.** Design §6.4 says the
   counter "increments when intervening deploys have occurred" without
   fixing the step. Call: +1 per feature deploy that follows ≥1
   intervening deploy, however many intervened. Reasoning: the counter's
   job is to order the feature line's generations; uniqueness across
   commits is already guaranteed by `g<sha>` (R-PRE-3). Counting
   intervening deploys instead would couple a branch's numbering to
   unrelated estate activity and make the counter non-reproducible from
   the line's own tags plus a boolean — the three-case rule of R-PRE-2
   is the weakest rule satisfying both of the design's stated properties
   (no increment without an intervening deploy; increment when one
   occurred).
7. **§13.7 — Build-metadata field order.** Design §6.4 explicitly leaves
   the exact field order to this spec. Call: the order of §7.3 —
   branch, `g<sha>`, actor, datetime, then Actions-only run/attempt,
   then the dirty marker last so it can never be mistaken for provenance.
   SHA length: minted tags carry the full 40-hex SHA so a minted string
   is unique without abbreviation-collision caveats; parsers accept
   7–40 so derived strings (git-describe abbreviations) still parse.
8. **§13.8 — Non-conforming historical tags are not lines.** The estate
   contains `fleet-static-<sha>` pins and a build-number series
   (tag-convention census, 2026-12-14). Call: they are ignored by the
   algebra (R-DOM-3); grandfathering (§11.5) extends only to tags in the
   ratified `<unit>/vX.Y.Z` form, per design §4 item 12's own example
   (`mcpx/v0.1.0`). Reasoning: treating a SHA pin as a version would
   poison `lastClean` for the fleet line; the fleet unit instead starts
   under §11.3 or from its first conforming tag, and C8 replaces the
   pin scheme outright.

## 14. Oracle index (for #25900)

| Oracle                         | Rule(s)           |
| ------------------------------ | ----------------- |
| `major-pinned-zero`            | R-DOM-1           |
| `version-file-bare`            | R-DOM-2           |
| `single-tag-form`              | R-DOM-3           |
| `clean-tag-shape`              | R-TAG-1           |
| `attestation-required`         | R-TAG-2           |
| `tag-immutability`             | R-TAG-3           |
| `same-commit-tag-set`          | R-TAG-4, R-BUMP-6 |
| `repo-bump-by-kind`            | R-BUMP-1, R-ORD-2 |
| `feature-deploy-no-clean-tags` | R-BUMP-2          |
| `class-precedence`             | R-BUMP-3          |
| `changed-units-only`           | R-BUMP-4          |
| `exactly-next`                 | R-BUMP-5          |
| `version-file-mirrors-tag`     | R-BUMP-7          |
| `kind-is-derived`              | R-KIND-1          |
| `prerelease-core-is-next`      | R-PRE-1           |
| `promotion-mints-cores`        | R-PRE-7           |
| `counter-rules`                | R-PRE-2           |
| `prerelease-string-unique`     | R-PRE-3           |
| `metadata-field-order`         | R-META-1          |
| `derivation-shape`             | R-PRE-4           |
| `dirty-never-deploys`          | R-PRE-5           |
| `counter-from-record`          | R-PRE-6           |
| `clean-order-is-lexicographic` | R-ORD-1           |
| `prerelease-sandwich`          | R-ORD-3           |
| `latest-is-a-pointer`          | R-ORD-4           |
| `attestation-complete`         | R-ATT-1           |
| `ledger-mirrors-tags`          | R-ATT-2           |
| `concurrent-deploys-serialize` | R-CON-1           |
| `deploy-tag-set-atomic`        | R-CON-2           |
| `redeploy-idempotent`          | R-CON-3           |

Every oracle is a property test over generated tag sets, deploy
sequences, and interleavings — not an example test — per the repo
testing doctrine (each test names its oracle; this table is the naming
contract between this spec and #25900).
