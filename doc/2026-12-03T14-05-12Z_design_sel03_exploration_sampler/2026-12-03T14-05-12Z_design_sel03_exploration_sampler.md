# SEL-03 — Versioned exploration profile and stable fixed-mass sampler

Issue: [#9493](https://github.com/developing-today/code/issues/9493)
(slice `SEL-03` of [#9204](https://github.com/developing-today/code/issues/9204),
program [#9196](https://github.com/developing-today/code/issues/9196)).
Status: **design record — the spec the build follows.** Under Drew's
2026-11-24 ruling on #9196, a design-only gate with no hard blocker is
void, and this slice's build task is already queued. This record turns
#9204's exploration formula into the exact profile, input, error,
generator and draw contract that the build in
`pkgs/fleet/crates/fleet-queue/src/work/selection.rs` writes against,
and names its acceptance tests. It decides what the merged SEL-04,
SEL-05 and SEL-07 records left to SEL-03 (§1). It enables nothing:
exploration stays off behind SEL-07's controls (§7).

Governing decisions consumed, not re-opened:

- **Component #9204 V2, "Candidate exploration configuration"** — the
  weight `w_i = exp(-ln(r)*(u_i-u_ref)/d) * n_bucket(i)^(-alpha)`,
  normalized over the eligible set; log weights with the maximum
  subtracted; `r>1`, `d>0`, `alpha>=0`, bucket width `>0`,
  `epsilon` in `[0,1]`, finite scores; invalid input is a typed error
  with no fallback random behaviour; bucket population counts
  distinct eligible canonical ids only; one frozen population,
  densities and mixture computed once,
  `q_i = (1-epsilon)*P_i + epsilon/N`; draws without replacement
  remove the chosen mass and renormalize, never recomputing density,
  weights or the mixture; candidate count is `min(k, eligible)`;
  underflow after stabilization is rejected, never a silent uniform
  draw. The historical values are simulation-only hypotheses.
- **FDR-PMO-008** (accepted local contract) — exploration is optional
  and disabled until calibrated; the historical settings stay a named
  simulation profile; any live profile needs its own version, a
  statistical evaluation and owner-approved thresholds; seed,
  algorithm, input snapshot and config are persisted for replay;
  importance stays null.
- **SEL-01** (#9491, on main) — `select()`, `SelectorCandidate`,
  `CandidateKey` and the urgent predicate. The sampler's population is
  SEL-01's eligible set; it never re-decides eligibility.
- **SEL-04 record**
  (`doc/2026-11-26T03-15-10Z_design_sel04_exploration_run_disposition_state_machine/`)
  — the run persists `profile_version`, `rng_algorithm`, `seed`, and
  per candidate `first_draw_mass` and `conditional_mass`; the seed is
  SHA-256 of JCS over
  `{authority_id, lane_id, run_id, candidate_set_hash, profile_version}`
  under the domain `fleet.exploration-seed/v1` (SEL-04 D3); an unknown
  or invalid profile returns SEL-03's typed error.
- **SEL-05 record**
  (`doc/2026-11-26T03-18-24Z_design_sel05_seeded_offline_selection_simulator/`)
  — the independent reference model and the exact (`1e-12`) and seeded
  (6-sigma) oracles. It reads `offset` and the boundary rule from the
  profile and uses "whatever SEL-03 pins" as the draw generator.
- **SEL-07 record and code** — `ExplorationMode::{Disabled, ShadowDraw}`
  and `exploration_run_gate`, with no value that enables exploration;
  `ShadowParts::exploration_sampler` reports `not_present` until this
  slice lands.

## 1. What this record decides

The merged sibling records leave these to SEL-03, and this record
fixes each one:

| Left open by                                                                   | Decided here                                                                                  |
| ------------------------------------------------------------------------------ | --------------------------------------------------------------------------------------------- |
| #9204 "specify bucket boundary convention and negative/offset score behaviour" | §3.3: half-open buckets anchored at the profile's `bucket_offset`, with `floor` for negatives |
| SEL-04 D1 step 8, D3                                                           | §3: the profile shape and its registry; §5: the generator                                     |
| SEL-05 D2, D3                                                                  | §3.3: `offset` and boundary rule; §5: the pinned generator                                    |
| SEL-05 D4 "duplicates collapse or are refused, per SEL-03"                     | §4.2: refused, typed                                                                          |
| SEL-05 D4 "null score refused as non-finite, typed"                            | §4.2: `untriaged_candidate`, typed                                                            |
| SEL-07 §3.4 `shadow_draw`                                                      | §7: what the sampler returns to a shadow report                                               |

## 2. Verified state on main `4a2705ce`

- `work/selection.rs` holds SEL-01 (selector, reason codes, urgent
  predicate), SEL-06 (fairness) and SEL-07 (controls, shadow report,
  `exploration_run_gate`). No profile, sampler or generator exists.
- `CandidateKey.urgency` is `Option<PriorityValue>`; a
  `PriorityValue` carries `profile_id`, `profile_version` and an `i64`
  value. `None` means untriaged.
- `fleet-queue` depends on no random-number crate. The only generator
  in the crate is `backoff.rs`'s xorshift for retry jitter, which its
  caller does not seed.
- `fleet-rust-tests.yml` runs the workspace tests nightly and on
  dispatch.

## 3. The exploration profile

### 3.1 Shape

```rust
pub struct ExplorationProfile {
    pub profile_id: &'static str,     // e.g. "historical"
    pub profile_version: &'static str, // e.g. "v0"
    pub use_class: ProfileUse,         // SimulationOnly | Live
    pub priority_profile: PriorityProfileRef, // whose urgency values it reads
    pub exploration_probability: f64,  // recorded, not used by the sampler (§6.3)
    pub candidate_count: u8,           // k, 1..=MAX_CANDIDATES
    pub preference_multiplier: f64,    // r
    pub preference_distance: f64,      // d
    pub density_exponent: f64,         // alpha
    pub bucket_width: i64,
    pub bucket_offset: i64,
    pub uniform_mixture: f64,          // epsilon
    pub reference_urgency: i64,        // u_ref
}
```

`MAX_CANDIDATES` is 8. SEL-04's candidate payload bound reads it.

`priority_profile` names the `profile_id@profile_version` of the
urgency values the profile was fitted to. Distance and bucket width
only mean something against one score scale, so a candidate whose
urgency belongs to another priority profile is refused (§4.2), never
rescaled.

### 3.2 The registry

Profiles live in one compiled, ordered table in `selection.rs`,
looked up by `(profile_id, profile_version)`. There is no runtime
profile file in this slice, and no profile is edited in place: a
change is a new version and a new row. A lookup of an unknown pair
returns `unknown_profile` (§4.1).

This slice registers exactly one profile:

| Field                     | `historical@v0`                                                    |
| ------------------------- | ------------------------------------------------------------------ |
| `use_class`               | `SimulationOnly`                                                   |
| `priority_profile`        | the charter's broad score scale, by the id PRI-01 registers for it |
| `exploration_probability` | 0.04                                                               |
| `candidate_count`         | 3                                                                  |
| `preference_multiplier`   | 1.25                                                               |
| `preference_distance`     | 200                                                                |
| `density_exponent`        | 0.5                                                                |
| `bucket_width`            | 200                                                                |
| `bucket_offset`           | 0                                                                  |
| `uniform_mixture`         | 0.05                                                               |
| `reference_urgency`       | 0                                                                  |

A `SimulationOnly` profile can be used by SEL-05 and by a SEL-07
`shadow_draw`. It is refused for a SEL-04 run with
`profile_not_live`, whatever the controls say. No `Live` profile is
registered here. Registering one is the "separately named live
profile" FDR-PMO-008 requires, in its own PR, with SEL-05's report
and Drew's thresholds; it is a calibration decision, not part of this
build.

Until PRI-01 registers an id for the charter's broad scale,
`historical@v0` names the id `charter-broad@v0` as a placeholder, and
SEL-05's fixtures build their `PriorityValue`s with that id. When
PRI-01 lands with a different id, that is a new profile version
(`historical@v1`), not an edit.

### 3.3 Buckets

A candidate with urgency `u` is in bucket
`b(u) = floor_div(u - bucket_offset, bucket_width)`, with `floor_div`
rounding toward negative infinity. So each bucket is the half-open
interval `[offset + b*width, offset + (b+1)*width)`; a score on a
boundary belongs to the bucket that starts there; negative scores and
scores below the offset are ordinary buckets with negative indices.
The subtraction is done in `i128`, so no `i64` input overflows.

`n_b` is the number of candidates in bucket `b` in the frozen
population (§6.1). Every candidate is in exactly one bucket, so
`n_b >= 1` for every bucket that holds a candidate.

### 3.4 Validation

`ExplorationProfile::validate()` runs at registry build in a test
(§9, test 3) and again on every lookup, and returns the first failing
rule as `invalid_profile` with its field:

- `preference_multiplier` finite and `> 1`;
- `preference_distance` finite and `> 0`;
- `density_exponent` finite and `>= 0`;
- `bucket_width >= 1`;
- `uniform_mixture` finite and in `[0, 1]`;
- `exploration_probability` finite and in `[0, 1]`;
- `candidate_count` in `1..=MAX_CANDIDATES`;
- `profile_id` and `profile_version` non-empty ASCII, `[a-z0-9_-]`.

## 4. Input and errors

### 4.1 The call

```rust
pub fn draw_exploration(
    profile: &ExplorationProfile,
    population: &[SelectorCandidate], // SEL-01's eligible set, canonical order
    seed: &[u8; 32],
    count: Option<u8>,                 // None = profile.candidate_count
) -> Result<ExplorationDraw, ExplorationError>;
```

The function is pure: no clock, no store, no environment, no global
generator. The caller passes SEL-01's eligible set, already filtered
by both predicates and every hard gate, and already past the urgent
gate. The sampler checks neither; it only refuses inputs it cannot
weigh (§4.2).

`count` lets SEL-04's `--count N` ask for fewer than the profile's
`k`; asking for more than `candidate_count` is `count_out_of_range`.

### 4.2 Typed errors

`ExplorationError` is one enum. Every variant is a refusal with no
draw: there is no partial draw and no fallback to a uniform draw.

| Code                       | When                                                                                                   |
| -------------------------- | ------------------------------------------------------------------------------------------------------ |
| `unknown_profile`          | registry lookup misses (raised by `profile(id, version)`)                                              |
| `invalid_profile`          | §3.4, with the field                                                                                   |
| `profile_not_live`         | a SEL-04 run asked for a `SimulationOnly` profile (raised by the run entry, not by `draw_exploration`) |
| `count_out_of_range`       | `count` is 0 or above `candidate_count`                                                                |
| `duplicate_candidate`      | two population entries share a canonical `(authority_id, work_id)`                                     |
| `untriaged_candidate`      | a candidate's `urgency` is `None`, with its id                                                         |
| `foreign_priority_profile` | a candidate's urgency belongs to another priority profile, with its id and profile                     |
| `weight_underflow`         | a stabilized weight is zero or subnormal (§6.2), with the id                                           |
| `degenerate_seed`          | all 32 seed bytes are zero (§5)                                                                        |

An empty population is not an error. It returns a draw with
`drawn: []`, matching #9204's "0 candidates emits no event" and
SEL-04's `nothing_to_explore`, which SEL-04 checks before calling.

Duplicates are refused rather than collapsed, because a duplicate in
SEL-01's output is a defect upstream, and collapsing it would hide
the defect while still producing a plausible draw. Untriaged
candidates are refused for the same reason the formula needs a
finite score: assigning them a score here would be fabricating
urgency. Whether exploration should reach untriaged work is a
calibration question for a later profile version (§11), not a
default buried in the sampler.

## 5. The pinned generator

`rng_algorithm = "xoshiro256starstar-v1"`:

- **State:** the 32-byte seed read as four `u64`s, little-endian, in
  order. SEL-04's seed is a SHA-256 output, so it is used as the state
  directly, with no further mixing. An all-zero state is the one
  state xoshiro cannot leave, so it is `degenerate_seed`.
- **Step:** xoshiro256\*\* 1.0 as published by Blackman and Vigna,
  written inline in `selection.rs`, std only, about fifteen lines.
- **Uniform:** `u = (next() >> 11) as f64 * 2^-53`, in `[0, 1)`.
- **One `u` per draw step**, so draw step `j` consumes exactly the
  `j`-th output. Nothing else reads the generator.
- **Test vector:** the generator's first outputs for a stated state
  are pinned in the test source, taken from the reference C
  implementation when the test is written (§9, test 4). They are
  not written into this record from memory.

No crate is added. `rand` and its algorithm choices can change
between versions; a generator a stored seed must replay for years
belongs in the source. Changing the algorithm is a new
`rng_algorithm` name, and stored runs keep replaying with the name
they recorded.

## 6. The sampler

### 6.1 Freeze

1. Check the population for duplicates, untriaged and foreign
   candidates (§4.2).
2. Keep SEL-01's canonical order (`compare_candidates`) as the
   population's order. Every later loop runs in that order, so the
   floating-point sums are the same on every run.
3. `N = population.len()`, `m = min(count, N)`.
4. Compute `n_b` for every bucket, once.

### 6.2 Masses, once

For each candidate `i`:

```text
l_i = -ln(r) * (u_i - u_ref) / d  -  alpha * ln(n_b(i))
```

computed in `f64` with `u_i - u_ref` taken in `i128` then converted.
Let `L = max_i l_i`. Then `w_i = exp(l_i - L)`; the largest is exactly

1. If any `w_i` is zero or subnormal, refuse with `weight_underflow`.
   `P_i = w_i / S` with `S` the Kahan-compensated sum of `w` in canonical
   order. Then `q_i = (1 - epsilon) * P_i + epsilon / N`; with
   `epsilon = 0` this is `P_i` exactly.

`u_ref` cancels in `P_i`; it is kept so that logged log weights are
readable, as #9204 says.

### 6.3 Draws

For step `j` from 1 to `m`:

1. `R_j` = Kahan sum, in canonical order, of `q` over candidates not
   yet drawn.
2. `t = u_j * R_j`.
3. Walk remaining candidates in canonical order, accumulating `q`;
   choose the first whose running sum exceeds `t`.
4. If rounding leaves no candidate chosen (the running total ended
   at or below `t`), choose the last remaining candidate in canonical
   order. This is the deterministic rounding tail, reachable only
   when `t` is within one ulp of `R_j`, and it is not a uniform
   fallback.
5. Record the chosen candidate, its `first_draw_mass = q_i` and its
   `conditional_mass = q_i / R_j`.

Nothing in the loop recomputes `n_b`, `w`, `P`, `epsilon/N` or `q`.
That is #9204's fixed-mass semantics, and SEL-05's reference model
checks it.

`exploration_probability` is not read by the sampler. Whether to
explore at all on a given pick is the caller's decision (SEL-04 and
the controls), so the probability is only recorded with the profile.

Cost is `O(N)` for masses and `O(mN)` for draws, as #9204 accepts for
small `k`. No prefix tree in this slice.

### 6.4 The result

```rust
pub struct ExplorationDraw {
    pub profile_id: String,
    pub profile_version: String,
    pub rng_algorithm: &'static str,
    pub eligible_count: usize,
    pub requested_count: u8,
    pub drawn: Vec<DrawnCandidate>, // in draw order
    pub masses: Vec<CandidateMass>, // every candidate, canonical order
}
pub struct DrawnCandidate { pub key: CandidateKey, pub first_draw_mass: f64, pub conditional_mass: f64 }
pub struct CandidateMass  { pub key: CandidateKey, pub bucket: i64, pub bucket_count: usize, pub log_weight: f64, pub q: f64 }
```

`drawn.len() < requested_count` exactly when the population is
smaller; it is never padded. `masses` is what `--explain` prints and
what SEL-05 compares to its reference. Masses cross the wire as
canonical decimal strings that round-trip the `f64`, as SEL-04 D2
already requires.

## 7. Feature-disabled default and shadow use

The sampler is a pure function behind no runtime flag of its own.
What keeps it off is SEL-07's controls, which already exist on main:

- With `exploration = disabled` (the default and the kill), nothing
  calls `draw_exploration`. `exploration_run_gate` refuses every
  SEL-04 run start, unchanged by this slice.
- With `exploration = shadow_draw`, a SEL-07 shadow report calls the
  sampler with a seed derived as SEL-04 D3 does, but with
  `run_id = 0` and the report's own fingerprint in its place, and
  records the draw in the report. It writes nothing else.
  `ShadowParts::default()` changes `exploration_sampler` from
  `not_present` to `applied` in the same PR that adds the sampler.
- There is still no control value that enables exploration. Adding
  one is SEL-07's change, after a `Live` profile exists (§3.2).

Rollback is reverting the PR. No stored data refers to the sampler
until SEL-04 persists runs.

## 8. Commands allocated to this slice

The census gives `queue.explore` and `flag.strategy` to SEL-03 as
primary. SEL-04 D12 owns the run commands. This slice owns only:

- `--strategy <profile_id@profile_version>`: which registered
  profile a run or a simulation uses. An unknown value is
  `unknown_profile`. Absent, there is no default profile; the command
  refuses, so no profile is ever chosen silently.
- The probabilities that `--explain` prints: `masses` from §6.4.

CLI-13 registers the spellings and CLI-02 parses them. This slice adds
no parser code.

## 9. Acceptance oracle, specified

All are future tests, written failing first, listed by exact name with
`-- --list` before running (a zero-test filter is not acceptance),
under
`cargo test --manifest-path pkgs/fleet/Cargo.toml -p fleet-queue --lib --features client,queue-broker <name>`,
run on GitHub-hosted CI, not on a laptop.

1. `pmo_selection_fixed_mass_probabilities` — the slice's first
   failing test, named by #9204. On the fixtures `N = 1, 2, 3, 5` with
   hand-computed masses written as literals in the test, `masses[].q`
   match within `1e-12`, `sum q` is 1 within `1e-12`, and each drawn
   candidate's `conditional_mass` equals `q_i / R_j` for the masses
   still undrawn at its step.
2. `pmo_selection_no_per_draw_recompute` — a population where
   removing the first pick would change a bucket count: the second
   step's conditional masses equal fixed-mass renormalization, and
   differ from what recomputing `n_b` would give.
3. `pmo_selection_registry_profiles_validate` — every registered
   profile passes `validate()`; ids are unique; `historical@v0` is
   `SimulationOnly` with the §3.2 values.
4. `pmo_selection_rng_matches_reference_vector` — the inline
   xoshiro256\*\* reproduces the pinned reference outputs for the
   pinned state, and the seed-to-state mapping is little-endian.
5. `pmo_selection_draw_is_deterministic` — the same profile,
   population and seed give byte-identical canonical JSON of the
   draw on two calls; a one-bit seed change changes at least one
   `u_j`.
6. `pmo_selection_bucket_boundaries_half_open` — scores at
   `offset + b*width` fall in bucket `b`; one below falls in `b-1`;
   negative scores and `i64::MIN`/`i64::MAX` bucket without panic.
7. `pmo_selection_invalid_profile_typed` — each §3.4 rule broken
   alone returns `invalid_profile` naming that field: `r = 1`,
   `d = 0`, `alpha < 0`, `bucket_width = 0`, `epsilon` below 0 and
   above 1, NaN in each `f64` field, `candidate_count` 0 and 9.
8. `pmo_selection_invalid_population_typed` — a duplicate id, an
   untriaged candidate, a foreign priority profile and an all-zero
   seed each return their §4.2 error and no draw.
9. `pmo_selection_weight_underflow_refused` — a score spread wide
   enough that a stabilized weight is subnormal returns
   `weight_underflow`, never a draw.
10. `pmo_selection_small_population_explicit` — `N = 0` returns an
    empty draw; `N = 1, 2` with `k = 3` return 1 and 2 drawn with
    `requested_count = 3`; `count = 0` and `count = k + 1` return
    `count_out_of_range`.
11. `pmo_selection_epsilon_edges` — `epsilon = 0` gives `q = P`
    exactly; `epsilon = 1` gives `q = 1/N` for all; `alpha = 0`
    ignores buckets.
12. `pmo_selection_sampler_off_by_default` — with
    `SelectionControls::default()`, `exploration_run_gate` still
    refuses, and a shadow report built with default controls does not
    call the sampler; `ShadowParts::default()` reports
    `exploration_sampler: applied`.

SEL-05's `pmo_selection_simulation_matches_reference` is the
independent check of tests 1, 2 and 5 against its own reference model
and is not part of this slice.

## 10. Gates and sequencing

- SEL-01 (#9491): landed; the population and `CandidateKey` come from
  it.
- SEL-07: landed; the controls that keep this off.
- PRI-01: soft. Only the priority-profile id of `historical@v0`
  depends on it, through the placeholder rule in §3.2.
- DST-05: soft. The sampler takes a population, not a snapshot; the
  snapshot is SEL-04's and SEL-07's input. DST-01's registration of
  the `fleet.exploration-seed/v1` domain is SEL-04's.
- Shared file: `work/selection.rs` is also edited by SEL-02, SEL-04
  and SEL-05 builds. Each lands in its own PR; whichever lands second
  merges main in, and the sampler stays a separate section of the
  file with its own `mod` block of tests.

Nothing here blocks the build. The live profile and enabling
exploration remain separately decided (§3.2, §7).

## 11. Revisit triggers

- PRI-01 registers the broad scale's id: issue `historical@v1`.
- SEL-05 reports on live-like distributions: propose a `Live`
  profile version with its own values.
- Exploration should reach untriaged work: a profile version that
  declares how an untriaged candidate is scored, decided with the
  calibration, not defaulted in the sampler.
- A population large enough that `O(mN)` matters: a prefix-sum draw,
  shipped only with a test that it matches §6.3's choices on the same
  seeds.

## 12. Requirement trace (design-level)

The slice's 27 allocated requirement IDs are carried by the component
trace in the issue body. At design level this record addresses the
slice's acceptance line from #9204: "exact tiny-population
first/marginal probabilities" (§6.2–§6.3, tests 1–2); "invalid input
typed" (§3.4, §4.2, tests 7–10); "bucket density frozen once" (§6.1,
test 2); "mixture masses frozen once; no per-draw density/epsilon
recomputation" (§6.3, tests 2 and 11). It also carries C-R004 and
H-R010's configurable function and candidate defaults as a named,
simulation-only profile (§3.2), C-R104 and O-R016's sampling without
replacement over the eligible population with seeded explanation
(§5, §6.4, test 5), and H-R036's "suggestions, not constants" by the
`SimulationOnly` class. Parser tests, the live profile, deployment
and live acceptance remain open evidence.

## 13. Non-goals

- Eligibility, the urgent gate and the comparator (SEL-01).
- Whether to explore on a pick, persisting runs and dispositions, and
  the seed's derivation inputs (SEL-04).
- The reference model, simulation and statistical calibration
  (SEL-05). Fairness (SEL-06). The controls (SEL-07).
- Any live profile, threshold or control value that enables
  exploration.
- Importance, or any axis besides effective urgency. #9204 keeps
  importance null until it is independently sourced.
- A random-number crate, a new crate, or a new store.
