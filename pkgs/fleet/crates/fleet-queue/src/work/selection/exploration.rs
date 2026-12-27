//! SEL-03 — the versioned exploration profile and the stable
//! fixed-mass sampler (developing-today/code#9493; design record
//! `doc/2026-12-03T14-05-12Z_design_sel03_exploration_sampler/`,
//! parent #9204).
//!
//! A pure function over SEL-01's eligible population: no clock, no
//! store, no environment and no global generator. It decides only
//! which candidates a bounded-exploration draw would show and with
//! what masses. It never claims, never writes and never decides
//! whether to explore at all; SEL-07's controls keep every caller
//! off (record §7), and SEL-04 persists runs.

use std::collections::{BTreeMap, BTreeSet};

use super::SelectorCandidate;
use crate::work::contracts::WorkRef;
use crate::work::priority::{CandidateKey, compare_candidates};

/// The most candidates any profile may draw (record §3.1).
pub const MAX_CANDIDATES: u8 = 8;

/// The generator this slice pins (record §5). A different
/// algorithm is a new name; stored runs replay with theirs.
pub const RNG_ALGORITHM: &str = "xoshiro256starstar-v1";

/// What a profile may be used for (record §3.2).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProfileUse {
    /// Simulation and shadow draws only; refused for a run.
    SimulationOnly,
    /// May back a SEL-04 run. No such profile is registered yet.
    Live,
}

/// The priority profile whose urgency values a profile was fitted
/// to. Distance and bucket width only mean something on one scale.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PriorityProfileRef {
    /// The priority profile id.
    pub profile_id: &'static str,
    /// The priority profile version.
    pub profile_version: &'static str,
}

/// A named, versioned exploration profile (record §3.1). Rows are
/// never edited in place: a change is a new version.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ExplorationProfile {
    /// The profile's name.
    pub profile_id: &'static str,
    /// The profile's version.
    pub profile_version: &'static str,
    /// Simulation-only or live.
    pub use_class: ProfileUse,
    /// Whose urgency values the profile reads.
    pub priority_profile: PriorityProfileRef,
    /// Recorded with the profile; the sampler does not read it
    /// (record §6.3).
    pub exploration_probability: f64,
    /// `k`: how many candidates a draw shows at most.
    pub candidate_count: u8,
    /// `r`, greater than 1.
    pub preference_multiplier: f64,
    /// `d`, greater than 0.
    pub preference_distance: f64,
    /// `alpha`, at least 0.
    pub density_exponent: f64,
    /// Bucket width, at least 1.
    pub bucket_width: i64,
    /// Where bucket 0 starts.
    pub bucket_offset: i64,
    /// `epsilon`, in `[0, 1]`.
    pub uniform_mixture: f64,
    /// `u_ref`; cancels under normalization (record §6.2).
    pub reference_urgency: i64,
}

/// The historical charter values, for simulation and comparison
/// only (#9204, FDR-PMO-008). The priority-profile id is the
/// placeholder of record §3.2 until PRI-01 registers one.
pub const HISTORICAL_V0: ExplorationProfile = ExplorationProfile {
    profile_id: "historical",
    profile_version: "v0",
    use_class: ProfileUse::SimulationOnly,
    priority_profile: PriorityProfileRef {
        profile_id: "charter-broad",
        profile_version: "v0",
    },
    exploration_probability: 0.04,
    candidate_count: 3,
    preference_multiplier: 1.25,
    preference_distance: 200.0,
    density_exponent: 0.5,
    bucket_width: 200,
    bucket_offset: 0,
    uniform_mixture: 0.05,
    reference_urgency: 0,
};

/// Every registered profile, in registry order (record §3.2).
pub const PROFILES: &[ExplorationProfile] = &[HISTORICAL_V0];

/// A typed refusal. Every variant means no draw at all: there is
/// no partial draw and no fallback to a uniform draw (record §4.2).
#[derive(Debug, Clone, PartialEq)]
pub enum ExplorationError {
    /// No registered profile has this id and version.
    UnknownProfile {
        /// The id asked for.
        profile_id: String,
        /// The version asked for.
        profile_version: String,
    },
    /// A profile field breaks its rule (record §3.4).
    InvalidProfile {
        /// The field that failed.
        field: &'static str,
    },
    /// A SEL-04 run asked for a simulation-only profile.
    ProfileNotLive {
        /// The profile's id.
        profile_id: String,
        /// The profile's version.
        profile_version: String,
    },
    /// `count` was 0 or above the profile's `candidate_count`.
    CountOutOfRange {
        /// The count asked for.
        count: u8,
        /// The profile's maximum.
        max: u8,
    },
    /// Two population entries share a canonical identity.
    DuplicateCandidate {
        /// The repeated identity.
        work: WorkRef,
    },
    /// A candidate has no urgency; none is fabricated.
    UntriagedCandidate {
        /// The candidate.
        work: WorkRef,
    },
    /// A candidate's urgency belongs to another priority profile.
    ForeignPriorityProfile {
        /// The candidate.
        work: WorkRef,
        /// Its urgency's `profile_id@profile_version`.
        found: String,
    },
    /// A stabilized weight is zero or subnormal (record §6.2).
    WeightUnderflow {
        /// The candidate whose weight underflowed.
        work: WorkRef,
    },
    /// All 32 seed bytes are zero (record §5).
    DegenerateSeed,
}

impl ExplorationError {
    /// The stable reason code (record §4.2).
    pub fn code(&self) -> &'static str {
        match self {
            ExplorationError::UnknownProfile { .. } => "unknown_profile",
            ExplorationError::InvalidProfile { .. } => "invalid_profile",
            ExplorationError::ProfileNotLive { .. } => "profile_not_live",
            ExplorationError::CountOutOfRange { .. } => "count_out_of_range",
            ExplorationError::DuplicateCandidate { .. } => "duplicate_candidate",
            ExplorationError::UntriagedCandidate { .. } => "untriaged_candidate",
            ExplorationError::ForeignPriorityProfile { .. } => "foreign_priority_profile",
            ExplorationError::WeightUnderflow { .. } => "weight_underflow",
            ExplorationError::DegenerateSeed => "degenerate_seed",
        }
    }
}

fn is_ident(text: &str) -> bool {
    !text.is_empty()
        && text
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_' || b == b'-')
}

impl ExplorationProfile {
    /// Check every rule of record §3.4, returning the first field
    /// that fails.
    pub fn validate(&self) -> Result<(), ExplorationError> {
        let fail = |field| Err(ExplorationError::InvalidProfile { field });
        if !is_ident(self.profile_id) {
            return fail("profile_id");
        }
        if !is_ident(self.profile_version) {
            return fail("profile_version");
        }
        if !(self.preference_multiplier.is_finite() && self.preference_multiplier > 1.0) {
            return fail("preference_multiplier");
        }
        if !(self.preference_distance.is_finite() && self.preference_distance > 0.0) {
            return fail("preference_distance");
        }
        if !(self.density_exponent.is_finite() && self.density_exponent >= 0.0) {
            return fail("density_exponent");
        }
        if self.bucket_width < 1 {
            return fail("bucket_width");
        }
        if !(self.uniform_mixture.is_finite() && (0.0..=1.0).contains(&self.uniform_mixture)) {
            return fail("uniform_mixture");
        }
        if !(self.exploration_probability.is_finite()
            && (0.0..=1.0).contains(&self.exploration_probability))
        {
            return fail("exploration_probability");
        }
        if self.candidate_count == 0 || self.candidate_count > MAX_CANDIDATES {
            return fail("candidate_count");
        }
        Ok(())
    }

    /// Refuse a simulation-only profile for a SEL-04 run (record
    /// §3.2). Shadow draws and simulation do not call this.
    pub fn require_live(&self) -> Result<(), ExplorationError> {
        match self.use_class {
            ProfileUse::Live => Ok(()),
            ProfileUse::SimulationOnly => Err(ExplorationError::ProfileNotLive {
                profile_id: self.profile_id.to_string(),
                profile_version: self.profile_version.to_string(),
            }),
        }
    }

    /// The half-open bucket of an urgency value (record §3.3):
    /// `floor((u - offset) / width)`, in `i128` so no input
    /// overflows.
    pub fn bucket(&self, urgency: i64) -> i64 {
        let shifted = i128::from(urgency) - i128::from(self.bucket_offset);
        let bucket = shifted.div_euclid(i128::from(self.bucket_width.max(1)));
        // With width 1 the quotient can leave the i64 range at the
        // extremes; clamp it there rather than wrap.
        i64::try_from(bucket).unwrap_or(if bucket < 0 { i64::MIN } else { i64::MAX })
    }
}

/// Look a profile up in the registry by id and version, and
/// validate it (record §3.2).
pub fn profile(
    profile_id: &str,
    profile_version: &str,
) -> Result<ExplorationProfile, ExplorationError> {
    let found = PROFILES
        .iter()
        .find(|p| p.profile_id == profile_id && p.profile_version == profile_version)
        .copied()
        .ok_or_else(|| ExplorationError::UnknownProfile {
            profile_id: profile_id.to_string(),
            profile_version: profile_version.to_string(),
        })?;
    found.validate()?;
    Ok(found)
}

/// xoshiro256** 1.0 (Blackman and Vigna), seeded from 32 bytes
/// read as four little-endian `u64`s (record §5).
#[derive(Debug, Clone)]
pub struct Xoshiro256StarStar {
    s: [u64; 4],
}

impl Xoshiro256StarStar {
    /// The generator for a 32-byte seed. An all-zero seed is the
    /// one state the generator cannot leave, so it is refused.
    pub fn from_seed(seed: &[u8; 32]) -> Result<Self, ExplorationError> {
        let mut s = [0u64; 4];
        for (word, chunk) in s.iter_mut().zip(seed.chunks_exact(8)) {
            let mut bytes = [0u8; 8];
            bytes.copy_from_slice(chunk);
            *word = u64::from_le_bytes(bytes);
        }
        if s == [0; 4] {
            return Err(ExplorationError::DegenerateSeed);
        }
        Ok(Xoshiro256StarStar { s })
    }

    /// The next output.
    pub fn next_u64(&mut self) -> u64 {
        let result = self.s[1].wrapping_mul(5).rotate_left(7).wrapping_mul(9);
        let t = self.s[1] << 17;
        self.s[2] ^= self.s[0];
        self.s[3] ^= self.s[1];
        self.s[1] ^= self.s[2];
        self.s[0] ^= self.s[3];
        self.s[2] ^= t;
        self.s[3] = self.s[3].rotate_left(45);
        result
    }

    /// A uniform value in `[0, 1)` from the top 53 bits.
    pub fn next_unit(&mut self) -> f64 {
        // Exact: a 53-bit integer converts to f64 without rounding.
        #[allow(clippy::cast_precision_loss)]
        let top = (self.next_u64() >> 11) as f64;
        top * (1.0 / 9_007_199_254_740_992.0)
    }
}

/// Kahan-compensated sum, in the order given.
fn kahan_sum(values: impl Iterator<Item = f64>) -> f64 {
    let mut sum = 0.0;
    let mut carry = 0.0;
    for value in values {
        let y = value - carry;
        let t = sum + y;
        carry = (t - sum) - y;
        sum = t;
    }
    sum
}

/// One candidate's frozen mass and how it was computed (what
/// `--explain` prints, record §6.4).
#[derive(Debug, Clone, PartialEq)]
pub struct CandidateMass {
    /// The candidate.
    pub key: CandidateKey,
    /// Its bucket index.
    pub bucket: i64,
    /// Candidates in that bucket in the frozen population.
    pub bucket_count: usize,
    /// `l_i` before stabilization.
    pub log_weight: f64,
    /// `q_i`, the first-draw mass.
    pub q: f64,
}

/// One drawn candidate, in draw order.
#[derive(Debug, Clone, PartialEq)]
pub struct DrawnCandidate {
    /// The candidate.
    pub key: CandidateKey,
    /// `q_i`.
    pub first_draw_mass: f64,
    /// The probability it had at its own draw step: `q_i / R_j`.
    pub conditional_mass: f64,
}

/// A draw's result (record §6.4).
#[derive(Debug, Clone, PartialEq)]
pub struct ExplorationDraw {
    /// The profile's id.
    pub profile_id: String,
    /// The profile's version.
    pub profile_version: String,
    /// [`RNG_ALGORITHM`].
    pub rng_algorithm: &'static str,
    /// `N`, the frozen population's size.
    pub eligible_count: usize,
    /// The count asked for.
    pub requested_count: u8,
    /// Drawn candidates, in draw order; never padded.
    pub drawn: Vec<DrawnCandidate>,
    /// Every candidate's mass, in canonical order.
    pub masses: Vec<CandidateMass>,
}

impl ExplorationDraw {
    /// A canonical JSON rendering: keys in fixed order, floats in
    /// Rust's shortest round-trip form. Two draws from the same
    /// inputs render to the same bytes.
    pub fn to_canonical_json(&self) -> String {
        let work = |k: &CandidateKey| {
            format!(
                "{{\"authority_id\":{:?},\"work_id\":{:?}}}",
                k.work.authority_id, k.work.work_id
            )
        };
        let drawn: Vec<String> = self
            .drawn
            .iter()
            .map(|d| {
                format!(
                    "{{\"conditional_mass\":\"{:?}\",\"first_draw_mass\":\"{:?}\",\"work\":{}}}",
                    d.conditional_mass,
                    d.first_draw_mass,
                    work(&d.key)
                )
            })
            .collect();
        let masses: Vec<String> = self
            .masses
            .iter()
            .map(|m| {
                format!(
                    "{{\"bucket\":\"{}\",\"bucket_count\":\"{}\",\"log_weight\":\"{:?}\",\"q\":\"{:?}\",\"work\":{}}}",
                    m.bucket,
                    m.bucket_count,
                    m.log_weight,
                    m.q,
                    work(&m.key)
                )
            })
            .collect();
        format!(
            "{{\"drawn\":[{}],\"eligible_count\":\"{}\",\"masses\":[{}],\"profile_id\":{:?},\"profile_version\":{:?},\"requested_count\":\"{}\",\"rng_algorithm\":{:?}}}",
            drawn.join(","),
            self.eligible_count,
            masses.join(","),
            self.profile_id,
            self.profile_version,
            self.requested_count,
            self.rng_algorithm
        )
    }
}

/// Draw up to `count` (default: the profile's `k`) candidates
/// without replacement from SEL-01's eligible population (record
/// §6). Pure and deterministic in its arguments; the population's
/// input order does not matter, since it is put in canonical order
/// first.
pub fn draw_exploration(
    profile: &ExplorationProfile,
    population: &[SelectorCandidate],
    seed: &[u8; 32],
    count: Option<u8>,
) -> Result<ExplorationDraw, ExplorationError> {
    profile.validate()?;
    let requested = count.unwrap_or(profile.candidate_count);
    if requested == 0 || requested > profile.candidate_count {
        return Err(ExplorationError::CountOutOfRange {
            count: requested,
            max: profile.candidate_count,
        });
    }
    let mut rng = Xoshiro256StarStar::from_seed(seed)?;

    // §6.1 Freeze: refuse what cannot be weighed, then put the
    // population in canonical order.
    let mut seen = BTreeSet::new();
    let mut keys: Vec<(CandidateKey, i64)> = Vec::with_capacity(population.len());
    for candidate in population {
        let key = &candidate.key;
        if !seen.insert(key.work.clone()) {
            return Err(ExplorationError::DuplicateCandidate {
                work: key.work.clone(),
            });
        }
        let urgency = key
            .urgency
            .as_ref()
            .ok_or_else(|| ExplorationError::UntriagedCandidate {
                work: key.work.clone(),
            })?;
        if urgency.profile_id != profile.priority_profile.profile_id
            || urgency.profile_version != profile.priority_profile.profile_version
        {
            return Err(ExplorationError::ForeignPriorityProfile {
                work: key.work.clone(),
                found: format!("{}@{}", urgency.profile_id, urgency.profile_version),
            });
        }
        keys.push((key.clone(), urgency.value));
    }
    // Every urgency shares one profile now, so the comparator
    // cannot fail; fall back to identity order only to stay total.
    keys.sort_by(|a, b| compare_candidates(&a.0, &b.0).unwrap_or_else(|_| a.0.work.cmp(&b.0.work)));

    let n = keys.len();
    let mut bucket_counts: BTreeMap<i64, usize> = BTreeMap::new();
    let buckets: Vec<i64> = keys.iter().map(|(_, u)| profile.bucket(*u)).collect();
    for b in &buckets {
        *bucket_counts.entry(*b).or_insert(0) += 1;
    }

    // §6.2 Masses, once.
    let ln_r = profile.preference_multiplier.ln();
    let log_weights: Vec<f64> = keys
        .iter()
        .zip(&buckets)
        .map(|((_, u), b)| {
            let delta = i128::from(*u) - i128::from(profile.reference_urgency);
            #[allow(clippy::cast_precision_loss)]
            let delta = delta as f64;
            let n_b = bucket_counts.get(b).copied().unwrap_or(1);
            #[allow(clippy::cast_precision_loss)]
            let n_b = n_b as f64;
            -ln_r * delta / profile.preference_distance - profile.density_exponent * n_b.ln()
        })
        .collect();
    let max_log = log_weights
        .iter()
        .copied()
        .fold(f64::NEG_INFINITY, f64::max);
    let mut weights = Vec::with_capacity(n);
    for ((key, _), l) in keys.iter().zip(&log_weights) {
        let w = (l - max_log).exp();
        if !w.is_normal() {
            return Err(ExplorationError::WeightUnderflow {
                work: key.work.clone(),
            });
        }
        weights.push(w);
    }
    let total = kahan_sum(weights.iter().copied());
    let epsilon = profile.uniform_mixture;
    #[allow(clippy::cast_precision_loss)]
    let uniform = if n == 0 { 0.0 } else { 1.0 / n as f64 };
    let q: Vec<f64> = weights
        .iter()
        .map(|w| {
            let p = w / total;
            if epsilon == 0.0 {
                p
            } else {
                (1.0 - epsilon) * p + epsilon * uniform
            }
        })
        .collect();

    // §6.3 Draws over the fixed masses.
    let m = usize::from(requested).min(n);
    let mut taken = vec![false; n];
    let mut drawn = Vec::with_capacity(m);
    for _ in 0..m {
        let remaining = kahan_sum((0..n).filter(|i| !taken[*i]).map(|i| q[i]));
        let target = rng.next_unit() * remaining;
        let mut running = 0.0;
        let mut chosen = None;
        let mut last = None;
        for i in (0..n).filter(|i| !taken[*i]) {
            running += q[i];
            last = Some(i);
            if running > target {
                chosen = Some(i);
                break;
            }
        }
        // The deterministic rounding tail (record §6.3 step 4).
        let Some(i) = chosen.or(last) else { break };
        taken[i] = true;
        drawn.push(DrawnCandidate {
            key: keys[i].0.clone(),
            first_draw_mass: q[i],
            conditional_mass: q[i] / remaining,
        });
    }

    let masses = keys
        .iter()
        .zip(&buckets)
        .zip(log_weights.iter().zip(&q))
        .map(|(((key, _), b), (l, q))| CandidateMass {
            key: key.clone(),
            bucket: *b,
            bucket_count: bucket_counts.get(b).copied().unwrap_or(0),
            log_weight: *l,
            q: *q,
        })
        .collect();

    Ok(ExplorationDraw {
        profile_id: profile.profile_id.to_string(),
        profile_version: profile.profile_version.to_string(),
        rng_algorithm: RNG_ALGORITHM,
        eligible_count: n,
        requested_count: requested,
        drawn,
        masses,
    })
}

#[cfg(test)]
#[allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::float_cmp
)]
mod tests {
    use super::*;
    use crate::work::priority::PriorityValue;
    use crate::work::selection::{GateState, TaskRequirements};

    const SEED: [u8; 32] = [7; 32];

    fn cand_in(id: &str, value: i64, profile_id: &str) -> SelectorCandidate {
        SelectorCandidate {
            key: CandidateKey {
                work: WorkRef::new("fleet-local", id).unwrap(),
                urgency: Some(PriorityValue {
                    profile_id: profile_id.to_string(),
                    profile_version: "v0".to_string(),
                    value,
                }),
                peer_rank: None,
                created_at: 0,
            },
            repo: "code".to_string(),
            requirements: TaskRequirements::default(),
            gates: GateState::ready(),
        }
    }

    fn cand(id: &str, value: i64) -> SelectorCandidate {
        cand_in(id, value, "charter-broad")
    }

    fn population(values: &[i64]) -> Vec<SelectorCandidate> {
        values
            .iter()
            .enumerate()
            .map(|(i, v)| cand(&(i + 1).to_string(), *v))
            .collect()
    }

    fn q_of(draw: &ExplorationDraw) -> Vec<f64> {
        draw.masses.iter().map(|m| m.q).collect()
    }

    fn close(a: f64, b: f64) -> bool {
        (a - b).abs() <= 1e-12
    }

    /// Record §9 test 1, the slice's first test (#9204): exact
    /// tiny-population masses, written as literals computed by hand
    /// from the formula, and conditional masses equal to fixed-mass
    /// renormalization at each step.
    #[test]
    fn pmo_selection_fixed_mass_probabilities() {
        let fixtures: [(&[i64], &[f64]); 4] = [
            (&[500], &[1.0]),
            (
                &[0, 200],
                &[0.552_777_777_777_777_8, 0.447_222_222_222_222_24],
            ),
            (
                &[100, 300, 350],
                &[
                    0.468_901_683_038_179_53,
                    0.272_489_424_079_711_55,
                    0.258_608_892_882_108_87,
                ],
            ),
            (
                &[-50, 0, 199, 200, 1000],
                &[
                    0.300_446_717_074_080_2,
                    0.204_233_426_155_520_98,
                    0.165_560_205_421_116_96,
                    0.229_750_036_428_264_64,
                    0.100_009_614_921_017_19,
                ],
            ),
        ];
        for (values, expected) in fixtures {
            let draw = draw_exploration(&HISTORICAL_V0, &population(values), &SEED, None).unwrap();
            let q = q_of(&draw);
            assert_eq!(q.len(), expected.len());
            for (got, want) in q.iter().zip(expected) {
                assert!(close(*got, *want), "{values:?}: {got} vs {want}");
            }
            assert!(close(q.iter().sum::<f64>(), 1.0));
            let mut removed = 0.0;
            for d in &draw.drawn {
                assert!(close(
                    d.conditional_mass,
                    d.first_draw_mass / (1.0 - removed)
                ));
                removed += d.first_draw_mass;
            }
            assert_eq!(draw.drawn.len(), values.len().min(3));
        }
    }

    /// Record §9 test 2: removing a drawn candidate never changes a
    /// bucket count, weight or mixture term for the next step.
    #[test]
    fn pmo_selection_no_per_draw_recompute() {
        // 100 and 150 share bucket 0; 300 is alone in bucket 1.
        let pop = population(&[100, 150, 300]);
        let draw = draw_exploration(&HISTORICAL_V0, &pop, &SEED, None).unwrap();
        let q = q_of(&draw);
        assert_eq!(draw.masses[0].bucket_count, 2);
        let first = &draw.drawn[0];
        let second = &draw.drawn[1];
        assert!(close(
            second.conditional_mass,
            second.first_draw_mass / (1.0 - first.first_draw_mass)
        ));
        // A recomputed second step over the two survivors would use
        // fresh bucket counts and epsilon/2; it must differ.
        let survivors: Vec<SelectorCandidate> = pop
            .iter()
            .filter(|c| c.key.work != first.key.work)
            .cloned()
            .collect();
        let recomputed = draw_exploration(&HISTORICAL_V0, &survivors, &SEED, None).unwrap();
        let recomputed_mass = recomputed
            .masses
            .iter()
            .find(|m| m.key.work == second.key.work)
            .unwrap()
            .q;
        assert!((recomputed_mass - second.conditional_mass).abs() > 1e-6);
        assert!(q.iter().all(|x| *x > 0.0));
    }

    /// Record §9 test 3.
    #[test]
    fn pmo_selection_registry_profiles_validate() {
        let mut ids = BTreeSet::new();
        for p in PROFILES {
            p.validate().unwrap();
            assert!(ids.insert((p.profile_id, p.profile_version)));
        }
        let historical = profile("historical", "v0").unwrap();
        assert_eq!(historical, HISTORICAL_V0);
        assert_eq!(historical.use_class, ProfileUse::SimulationOnly);
        assert_eq!(historical.candidate_count, 3);
        assert_eq!(historical.preference_multiplier, 1.25);
        assert_eq!(historical.preference_distance, 200.0);
        assert_eq!(historical.density_exponent, 0.5);
        assert_eq!(historical.bucket_width, 200);
        assert_eq!(historical.bucket_offset, 0);
        assert_eq!(historical.uniform_mixture, 0.05);
        assert_eq!(historical.exploration_probability, 0.04);
        assert_eq!(
            historical.require_live().unwrap_err().code(),
            "profile_not_live"
        );
        assert_eq!(
            profile("historical", "v9").unwrap_err().code(),
            "unknown_profile"
        );
    }

    /// Record §9 test 4: the published xoshiro256** sequence for the
    /// state `[1, 2, 3, 4]`, and the little-endian seed mapping.
    #[test]
    fn pmo_selection_rng_matches_reference_vector() {
        let mut seed = [0u8; 32];
        for (i, word) in [1u64, 2, 3, 4].iter().enumerate() {
            seed[i * 8..i * 8 + 8].copy_from_slice(&word.to_le_bytes());
        }
        let mut rng = Xoshiro256StarStar::from_seed(&seed).unwrap();
        let expected: [u64; 10] = [
            11_520,
            0,
            1_509_978_240,
            1_215_971_899_390_074_240,
            1_216_172_134_540_287_360,
            607_988_272_756_665_600,
            16_172_922_978_634_559_625,
            8_476_171_486_693_032_832,
            10_595_114_339_597_558_777,
            2_904_607_092_377_533_576,
        ];
        for want in expected {
            assert_eq!(rng.next_u64(), want);
        }
        let mut unit = Xoshiro256StarStar::from_seed(&SEED).unwrap();
        for _ in 0..1000 {
            let u = unit.next_unit();
            assert!((0.0..1.0).contains(&u));
        }
    }

    /// Record §9 test 5.
    #[test]
    fn pmo_selection_draw_is_deterministic() {
        let pop = population(&[10, 20, 30, 40, 50, 70, 90, 400, 800]);
        let a = draw_exploration(&HISTORICAL_V0, &pop, &SEED, None).unwrap();
        let mut reversed = pop.clone();
        reversed.reverse();
        let b = draw_exploration(&HISTORICAL_V0, &reversed, &SEED, None).unwrap();
        assert_eq!(a.to_canonical_json(), b.to_canonical_json());
        assert_eq!(a.rng_algorithm, RNG_ALGORITHM);
        let mut flipped = SEED;
        flipped[0] ^= 1;
        let mut r1 = Xoshiro256StarStar::from_seed(&SEED).unwrap();
        let mut r2 = Xoshiro256StarStar::from_seed(&flipped).unwrap();
        assert!((0..3).any(|_| r1.next_unit() != r2.next_unit()));
    }

    /// Record §9 test 6.
    #[test]
    fn pmo_selection_bucket_boundaries_half_open() {
        let p = ExplorationProfile {
            bucket_offset: 50,
            ..HISTORICAL_V0
        };
        assert_eq!(p.bucket(50), 0);
        assert_eq!(p.bucket(249), 0);
        assert_eq!(p.bucket(250), 1);
        assert_eq!(p.bucket(49), -1);
        assert_eq!(p.bucket(-150), -1);
        assert_eq!(p.bucket(-151), -2);
        let _ = p.bucket(i64::MIN);
        let _ = p.bucket(i64::MAX);
        let one = ExplorationProfile {
            bucket_width: 1,
            bucket_offset: i64::MAX,
            ..HISTORICAL_V0
        };
        assert_eq!(one.bucket(i64::MIN), i64::MIN);
    }

    /// Record §9 test 7: each rule broken alone names its field.
    #[test]
    fn pmo_selection_invalid_profile_typed() {
        let cases: Vec<(ExplorationProfile, &str)> = vec![
            (
                ExplorationProfile {
                    preference_multiplier: 1.0,
                    ..HISTORICAL_V0
                },
                "preference_multiplier",
            ),
            (
                ExplorationProfile {
                    preference_multiplier: f64::NAN,
                    ..HISTORICAL_V0
                },
                "preference_multiplier",
            ),
            (
                ExplorationProfile {
                    preference_distance: 0.0,
                    ..HISTORICAL_V0
                },
                "preference_distance",
            ),
            (
                ExplorationProfile {
                    preference_distance: f64::NAN,
                    ..HISTORICAL_V0
                },
                "preference_distance",
            ),
            (
                ExplorationProfile {
                    density_exponent: -0.1,
                    ..HISTORICAL_V0
                },
                "density_exponent",
            ),
            (
                ExplorationProfile {
                    density_exponent: f64::NAN,
                    ..HISTORICAL_V0
                },
                "density_exponent",
            ),
            (
                ExplorationProfile {
                    bucket_width: 0,
                    ..HISTORICAL_V0
                },
                "bucket_width",
            ),
            (
                ExplorationProfile {
                    uniform_mixture: -0.01,
                    ..HISTORICAL_V0
                },
                "uniform_mixture",
            ),
            (
                ExplorationProfile {
                    uniform_mixture: 1.01,
                    ..HISTORICAL_V0
                },
                "uniform_mixture",
            ),
            (
                ExplorationProfile {
                    uniform_mixture: f64::NAN,
                    ..HISTORICAL_V0
                },
                "uniform_mixture",
            ),
            (
                ExplorationProfile {
                    exploration_probability: f64::NAN,
                    ..HISTORICAL_V0
                },
                "exploration_probability",
            ),
            (
                ExplorationProfile {
                    candidate_count: 0,
                    ..HISTORICAL_V0
                },
                "candidate_count",
            ),
            (
                ExplorationProfile {
                    candidate_count: 9,
                    ..HISTORICAL_V0
                },
                "candidate_count",
            ),
            (
                ExplorationProfile {
                    profile_id: "",
                    ..HISTORICAL_V0
                },
                "profile_id",
            ),
            (
                ExplorationProfile {
                    profile_version: "V0",
                    ..HISTORICAL_V0
                },
                "profile_version",
            ),
        ];
        let pop = population(&[10, 20]);
        for (p, field) in cases {
            assert_eq!(
                p.validate(),
                Err(ExplorationError::InvalidProfile { field })
            );
            assert_eq!(
                draw_exploration(&p, &pop, &SEED, None),
                Err(ExplorationError::InvalidProfile { field })
            );
        }
    }

    /// Record §9 test 8.
    #[test]
    fn pmo_selection_invalid_population_typed() {
        let mut dup = population(&[10, 20]);
        dup.push(cand("1", 30));
        assert_eq!(
            draw_exploration(&HISTORICAL_V0, &dup, &SEED, None)
                .unwrap_err()
                .code(),
            "duplicate_candidate"
        );
        let mut untriaged = population(&[10]);
        untriaged[0].key.urgency = None;
        assert_eq!(
            draw_exploration(&HISTORICAL_V0, &untriaged, &SEED, None)
                .unwrap_err()
                .code(),
            "untriaged_candidate"
        );
        let foreign = vec![cand("1", 10), cand_in("2", 20, "queue")];
        assert_eq!(
            draw_exploration(&HISTORICAL_V0, &foreign, &SEED, None)
                .unwrap_err()
                .code(),
            "foreign_priority_profile"
        );
        assert_eq!(
            draw_exploration(&HISTORICAL_V0, &population(&[10]), &[0; 32], None),
            Err(ExplorationError::DegenerateSeed)
        );
    }

    /// Record §9 test 9.
    #[test]
    fn pmo_selection_weight_underflow_refused() {
        // ln(1.25) * 1e6 / 200 is about 1116, past exp's normal range.
        let err = draw_exploration(&HISTORICAL_V0, &population(&[0, 1_000_000]), &SEED, None)
            .unwrap_err();
        assert_eq!(err.code(), "weight_underflow");
    }

    /// Record §9 test 10.
    #[test]
    fn pmo_selection_small_population_explicit() {
        let empty = draw_exploration(&HISTORICAL_V0, &[], &SEED, None).unwrap();
        assert!(empty.drawn.is_empty() && empty.masses.is_empty());
        assert_eq!(empty.eligible_count, 0);
        for n in [1usize, 2] {
            let values: Vec<i64> = (0..n).map(|i| i64::try_from(i).unwrap() * 10).collect();
            let draw = draw_exploration(&HISTORICAL_V0, &population(&values), &SEED, None).unwrap();
            assert_eq!(draw.drawn.len(), n);
            assert_eq!(draw.requested_count, 3);
            let unique: BTreeSet<_> = draw.drawn.iter().map(|d| d.key.work.clone()).collect();
            assert_eq!(unique.len(), n);
        }
        let pop = population(&[10, 20, 30, 40]);
        assert_eq!(
            draw_exploration(&HISTORICAL_V0, &pop, &SEED, Some(2))
                .unwrap()
                .drawn
                .len(),
            2
        );
        for bad in [0u8, 4] {
            assert_eq!(
                draw_exploration(&HISTORICAL_V0, &pop, &SEED, Some(bad)),
                Err(ExplorationError::CountOutOfRange { count: bad, max: 3 })
            );
        }
    }

    /// Record §9 test 11.
    #[test]
    fn pmo_selection_epsilon_edges() {
        let values = [10, 250, 260, 900];
        let none = ExplorationProfile {
            uniform_mixture: 0.0,
            ..HISTORICAL_V0
        };
        let draw = draw_exploration(&none, &population(&values), &SEED, None).unwrap();
        let weights: Vec<f64> = draw.masses.iter().map(|m| m.log_weight.exp()).collect();
        let total: f64 = weights.iter().sum();
        for (m, w) in draw.masses.iter().zip(&weights) {
            assert!(close(m.q, w / total));
        }
        let all = ExplorationProfile {
            uniform_mixture: 1.0,
            ..HISTORICAL_V0
        };
        let draw = draw_exploration(&all, &population(&values), &SEED, None).unwrap();
        assert!(draw.masses.iter().all(|m| close(m.q, 0.25)));
        let flat = ExplorationProfile {
            density_exponent: 0.0,
            uniform_mixture: 0.0,
            ..HISTORICAL_V0
        };
        let draw = draw_exploration(&flat, &population(&[250, 260]), &SEED, None).unwrap();
        let ratio = draw.masses[0].q / draw.masses[1].q;
        assert!(close(ratio, 1.25f64.powf(10.0 / 200.0)));
    }
}
