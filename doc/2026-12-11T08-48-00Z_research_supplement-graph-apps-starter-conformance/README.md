# Supplement — External-Graph App Kinds and the Starter Conformance Library (Calculators, Calendars, Classic Games)

- **Programme:** ID Research Fan-Out (`developing-today/code#18437`) — research-supplement workstream, tracked by `developing-today/code#21513` (under `developing-today/code#20785`)
- **Annotates:** Track F record, §1 & §2 (`IDEA-0452`) — [`doc/2026-12-02T19-30-00Z_research_track-f-apps-starter-library-roc/README.md`](../2026-12-02T19-30-00Z_research_track-f-apps-starter-library-roc/README.md)
- **Cells covered:** `F7`–`F9` (batch `21513-b9`)
- **Date (UTC):** `2026-12-11`
- **Method & citation discipline:** Every external claim cites a live-verified primary specification or canonical reference URL (all URLs in §7 verified HTTP 200 on `2026-12-11`). Inference is marked as inference. Strictly additive: edits no frozen track record, changes no inventory status, closes nothing.

## 1. Why this supplement exists

Track F §1 proposes new app kinds that read and write graph entities outside their own world state, and §2 defines the **Starter Conformance Library (`IDEA-0452`)** over 42 landed apps — spanning 5 calculators (§2.2), 2 calendars (§2.3), and 32 classic games (§2.4). A term census of the frozen Track F record (`2026-12-11`) uncovers two subtle determinism traps in the starter library itself: `IEEE 754` appears **0** times, `arbitrary-precision` appears **0** times, `decimal` appears **1** time, and `RRULE` appears **1** time. Because these starter apps are explicitly designed as **cross-platform conformance oracles**, numerical or calendrical non-determinism inside them would turn the conformance suite itself flaky across Web, Native, TUI, and embedded hosts.

## 2. Calculator family (§2.2) — IEEE 754 vs. exact decimal/rational determinism

### Deployed standards and failure modes

- **IEEE 754 binary floating-point (source S1)** suffers from well-known cross-platform representation and rounding traps: `0.1 + 0.2 != 0.3` in binary64, transcendental functions (`sin`, `pow`, `log`) vary by 1 ULP across libm implementations, and NaN payload canonicalization differs across CPU architectures and Wasm/JS runtimes.
- **Consequence for ID's 5-calculator conformance suite:** A financial or programmer calculator built on raw host `f64` will fail bit-exact journal replay (`Track G`) across x86_64, ARM64, and WebAssembly hosts.
- **Concrete rule for `IDEA-0452`:** The basic/financial calculators MUST use fixed-scale decimal or exact rational arithmetic (deterministic integer backing), and scientific calculators MUST pin a pure software transcendental math library (or explicit ULP tolerance in conformance fixtures, never ambient host `libm`).

## 3. Calendar family (§2.3) — RFC 5545 / RFC 7986 `RRULE` and IANA TZDB pinning

### Deployed standards and failure modes

- **RFC 5545 (iCalendar, source S2)** and **RFC 7986 (New Properties for iCalendar, source S3)** define interoperable events (`VEVENT`), tasks (`VTODO`), and recurrence rules (`RRULE`).
- **IANA Time Zone Database (TZDB, source S4)** updates multiple times per year as governments alter Daylight Saving Time rules.
- **Failure mode:** Storing expanded UTC timestamps alone breaks when a country cancels DST; storing floating local times + `RRULE` without pinning the **TZDB release version** causes two peers running different OS updates to compute different meeting times from the exact same graph node!
- **Concrete rule for `IDEA-0452`:** Calendar apps must store canonical wall-clock local time + IANA zone ID + `RRULE` (RFC 5545) AND record the `tzdb_version` in deterministic evaluation receipts (`Track G` Level 2 Reproducible-with-Dependencies) so replays remain reproducible and cross-peer TZDB skew surfaces explicitly.

## 4. Classic games (§2.4) and external-graph apps (§1) — canonical move transcripts & scoped mutations

### Learnings from Portable Game Notation (PGN)

**Portable Game Notation (PGN, source S5)** became the universal interchange format for chess because it separates the **canonical move sequence** (deterministic state transitions from a known initial position) from optional commentary, clocks, and UI annotations.

- **For classic games (`IDEA-0452` §2.4):** Every conformance game should expose a pure `(state, move) -> Result<state, InvalidMove>` reducer whose journal entries are canonical move records — allowing identical golden-game replay tests across Web, TUI, Gemini, and hardware shells.
- **For external-graph apps (§1):** Apps that mutate external user nodes (e.g., a calendar app updating a shared Atlas note or a task tracker linking a world) must declare explicit **graph-predicate write scopes** in `app.toml` (linking to Track D `IDEA-0446`) and emit dry-run mutation previews before committing, preventing confused-deputy writes across unrelated user namespaces.

## 5. Extracted ideas — mapping to ID

| Precedent mechanism                             | Track F counterpart                 | Verdict for ID                                                            |
| ----------------------------------------------- | ----------------------------------- | ------------------------------------------------------------------------- |
| Exact decimal/rational math vs. IEEE 754 `libm` | §2.2 5-calculator conformance suite | **Steal** exact decimal/rational math for bit-exact cross-host replay     |
| RFC 5545 / 7986 `RRULE` + IANA TZDB version pin | §2.3 2-calendar conformance suite   | **Steal** wall-clock + zone ID + explicit `tzdb_version` dependency pin   |
| PGN canonical move transcripts                  | §2.4 32-game conformance matrix     | **Steal** pure deterministic move reducers with golden transcript vectors |
| Scoped graph-predicate write manifests          | §1 external-graph-manipulating apps | **Adapt** explicit predicate-scoped write caps + dry-run preview          |

## 6. Annotations on the frozen Track F record

- **Annotation F7 (Track F §2.2 — Missing IEEE 754 / decimal determinism contract):** `IEEE 754` and `arbitrary-precision` each appear **0** times in Track F. Because calculators serve as Level 1/2 starter conformance oracles, Track F §2.2 should explicitly mandate exact decimal/rational arithmetic (or pinned software math) rather than ambient host `f64`/`libm`.
- **Annotation F8 (Track F §2.3 — Missing `RRULE` + IANA TZDB pinning):** `RRULE` appears only once in Track F. Calendar conformance (`#21552`, `#21871`) requires storing RFC 5545 wall-clock rules + IANA timezone IDs and declaring `tzdb_version` as an explicit pinned dependency so OS timezone updates never silently diverge peer calendars.
- **Annotation F9 (Track F §1 — Confused-deputy guard for external-graph apps):** Track F §1's new external-data app kinds should explicitly require predicate-scoped write capabilities and dry-run diff previews so a third-party utility cannot silently overwrite arbitrary user graph nodes outside its declared domain.

## 7. Verified sources (checked HTTP 200 on 2026-12-11)

- **S1.** IEEE 754 floating-point arithmetic standard overview (binary rounding and cross-platform caveats): <https://en.wikipedia.org/wiki/IEEE_754>
- **S2.** IETF RFC 5545 — Internet Calendaring and Scheduling Core Object Specification (iCalendar, `VEVENT`, `VTODO`, `RRULE`): <https://www.rfc-editor.org/info/rfc5545/>
- **S3.** IETF RFC 7986 — New Properties for iCalendar: <https://www.rfc-editor.org/info/rfc7986/>
- **S4.** IANA Time Zone Database (TZDB): <https://www.iana.org/time-zones>
- **S5.** Portable Game Notation (PGN) canonical move transcript overview: <https://en.wikipedia.org/wiki/Portable_Game_Notation>
- **Repo primary:** `doc/2026-12-02T19-30-00Z_research_track-f-apps-starter-library-roc/README.md` (§1, §2).
  | Precedent mechanism | Track F counterpart | Verdict for ID |
  | --- | --- | --- |
  | Exact decimal/rational math vs. IEEE 754 `libm` | §2.2 5-calculator conformance suite | **Steal** exact decimal/rational math for bit-exact cross-host replay |
  | RFC 5545 / 7986 `RRULE` + IANA TZDB version pin | §2.3 2-calendar conformance suite | **Steal** wall-clock + zone ID + explicit `tzdb_version` dependency pin |
  | PGN canonical move transcripts | §2.4 32-game conformance matrix | **Steal** pure deterministic move reducers with golden transcript vectors |
  | Scoped graph-predicate write manifests | §1 external-graph-manipulating apps | **Adapt** explicit predicate-scoped write caps + dry-run preview |
