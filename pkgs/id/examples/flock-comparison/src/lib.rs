//! Stable, headless comparison of solver-specific physical measurements.
//!
//! Both backends consume the same checked-in 256-row FLOCK1 trace. Their
//! replay exactness oracles remain local to each backend; this report compares
//! named measurements only and does not imply interchangeable state or a
//! production peer handoff.
//!
//! Pure native Rust physics comparison harness; invokes no Wasm guest ABI
//! exports (see `../../roc-web-wasm/ABI.md` for `roc-web-wasm` ABI v1).

use serde::Serialize;

#[cfg(test)]
const MAX_NORMALIZED_RESTING_PENETRATION: f32 = 0.1;
#[cfg(test)]
const MIN_CONTACT_STARTS: usize = 4;
#[cfg(test)]
const MAX_CONTACT_EVENTS: usize = 128;
#[cfg(test)]
const MIN_WAKE_EVENTS: usize = 1;
#[cfg(test)]
const MIN_PEAK_SPEED: f32 = 20.0;
#[cfg(test)]
const MAX_PEAK_SPEED: f32 = 10_000.0;

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct SolverReport {
    pub finite_state: bool,
    pub max_normalized_resting_penetration: f32,
    pub contact_start_count: usize,
    pub contact_stop_count: usize,
    pub sleep_event_count: usize,
    pub wake_event_count: usize,
    pub peak_projectile_speed_m_per_s: f32,
    pub dual_wall_contact_ticks: usize,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ComparisonReport {
    pub schema: &'static str,
    pub trace: &'static str,
    pub ticks: u32,
    pub normalization: &'static str,
    pub rapier: SolverReport,
    pub avian: SolverReport,
    pub differences: MeasurementDifferences,
    pub limitations: &'static str,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct MeasurementDifferences {
    pub contact_start_count_avian_minus_rapier: i64,
    pub wake_event_count_avian_minus_rapier: i64,
    pub dual_wall_contact_ticks_avian_minus_rapier: i64,
    pub peak_speed_m_per_s_avian_minus_rapier: f32,
}

fn report(
    finite_state: bool,
    max_normalized_resting_penetration: f32,
    contact_start_count: usize,
    contact_stop_count: usize,
    sleep_event_count: usize,
    wake_event_count: usize,
    peak_projectile_speed_m_per_s: f32,
    dual_wall_contact_ticks: usize,
) -> SolverReport {
    SolverReport {
        finite_state,
        max_normalized_resting_penetration,
        contact_start_count,
        contact_stop_count,
        sleep_event_count,
        wake_event_count,
        peak_projectile_speed_m_per_s,
        dual_wall_contact_ticks,
    }
}

/// Run both original fixtures and return normalized, solver-local outcomes.
pub fn compare() -> Result<ComparisonReport, String> {
    let rapier = id_flock_rapier_replay::comparison_metrics()
        .map_err(|error| format!("Rapier fixture failed: {error}"))?;
    let avian = id_flock_avian::comparison_metrics();

    Ok(ComparisonReport {
        schema: "flock-solver-comparison/v1",
        trace: "FLOCK1:shared-256-row-policy;seed=7;tick-prefix=260",
        ticks: 260,
        normalization: "resting penetration divided by 1m body height; speed in m/s",
        differences: MeasurementDifferences {
            contact_start_count_avian_minus_rapier: avian.contact_start_count as i64
                - rapier.contact_start_count as i64,
            wake_event_count_avian_minus_rapier: avian.wake_event_count as i64
                - rapier.wake_event_count as i64,
            dual_wall_contact_ticks_avian_minus_rapier: avian.dual_wall_contact_ticks as i64
                - rapier.dual_wall_contact_ticks as i64,
            peak_speed_m_per_s_avian_minus_rapier: avian.peak_projectile_speed
                - rapier.peak_projectile_speed,
        },
        rapier: report(
            rapier.finite_state,
            rapier.max_normalized_resting_penetration,
            rapier.contact_start_count,
            rapier.contact_stop_count,
            rapier.sleep_event_count,
            rapier.wake_event_count,
            rapier.peak_projectile_speed,
            rapier.dual_wall_contact_ticks,
        ),
        avian: report(
            avian.finite_state,
            avian.max_normalized_resting_penetration,
            avian.contact_start_count,
            avian.contact_stop_count,
            avian.sleep_event_count,
            avian.wake_event_count,
            avian.peak_projectile_speed,
            avian.dual_wall_contact_ticks,
        ),
        limitations: "Solver-specific measurements only; no bitwise parity, portable state, or production peer handoff is established.",
    })
}

#[cfg(test)]
fn assert_solver_bounds(name: &str, report: &SolverReport) {
    assert!(
        report.finite_state,
        "{name}: every measured body state must be finite"
    );
    assert!(
        report.max_normalized_resting_penetration.is_finite()
            && (0.0..=MAX_NORMALIZED_RESTING_PENETRATION)
                .contains(&report.max_normalized_resting_penetration),
        "{name}: normalized resting penetration exceeded bound: {}",
        report.max_normalized_resting_penetration
    );
    assert!(
        (MIN_CONTACT_STARTS..=MAX_CONTACT_EVENTS).contains(&report.contact_start_count),
        "{name}: contact starts outside named range: {}",
        report.contact_start_count
    );
    assert!(report.contact_stop_count <= MAX_CONTACT_EVENTS);
    assert!(report.sleep_event_count >= 1);
    assert!(report.wake_event_count >= MIN_WAKE_EVENTS);
    assert!(
        report.peak_projectile_speed_m_per_s.is_finite()
            && (MIN_PEAK_SPEED..=MAX_PEAK_SPEED).contains(&report.peak_projectile_speed_m_per_s),
        "{name}: peak speed outside named range: {}",
        report.peak_projectile_speed_m_per_s
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shared_trace_reports_bounded_backend_specific_invariants() {
        // Oracle: each backend must independently stay within named physical
        // bounds; cross-backend values are reported, never asserted equal.
        let result = compare().unwrap();
        assert_eq!(result.schema, "flock-solver-comparison/v1");
        assert_eq!(result.ticks, 260);
        assert_eq!(
            result.trace,
            "FLOCK1:shared-256-row-policy;seed=7;tick-prefix=260"
        );
        assert_solver_bounds("Rapier", &result.rapier);
        assert_solver_bounds("Avian", &result.avian);
        assert_eq!(result.avian.dual_wall_contact_ticks, 0);
        assert!(result.rapier.dual_wall_contact_ticks > 0);
        assert!(result.limitations.contains("no bitwise parity"));
        let json = serde_json::to_string(&result).unwrap();
        assert!(json.contains("\"dual_wall_contact_ticks\""));
        assert!(json.contains("\"differences\""));
        println!("{json}");
    }

    #[test]
    fn named_oracle_rejects_non_finite_states_and_excess_penetration() {
        let mut sample = report(true, 0.0, 4, 0, 1, 1, 21.0, 0);
        assert_solver_bounds("sample", &sample);
        sample.finite_state = false;
        assert!(std::panic::catch_unwind(|| assert_solver_bounds("sample", &sample)).is_err());
        sample.finite_state = true;
        sample.max_normalized_resting_penetration = f32::NAN;
        assert!(std::panic::catch_unwind(|| assert_solver_bounds("sample", &sample)).is_err());
        sample.max_normalized_resting_penetration = 0.11;
        assert!(std::panic::catch_unwind(|| assert_solver_bounds("sample", &sample)).is_err());
    }
}
