//! Property-based tests for `world_session/audit.rs` and
//! `world_session/tilt.rs` (`id-worlds` Wave 36 audit, Refs #20785).
//!
//! Exercises `AngularRateSample` finite-axis validation, accessor round-trips,
//! non-finite rejection (`NaN`, `+inf`, `-inf`), and session-layer audit
//! record emission via `run_session` under default crate features.
//!
//! ABI drift-audit note: pure-Rust property-based test exercising
//! `pkgs/id/crates/id-worlds/src/world_session/audit.rs` and
//! `pkgs/id/crates/id-worlds/src/world_session/tilt.rs` with zero FFI exports
//! or host shims. Canonical Roc/WASM host ABI contracts live in
//! `pkgs/id/examples/roc-world/ABI.md`, `pkgs/id/examples/roc-world/platform.roc`,
//! `pkgs/id/examples/roc-web-wasm/ABI.md`, `pkgs/id/examples/roc-web-wasm/platform.roc`,
//! and `pkgs/id/examples/roc-stdio/platform.roc` (Refs #20792, Refs #20785).

use std::collections::VecDeque;

use id_worlds::world::{WorldCore, WorldHandle, WorldLimits};
use id_worlds::world_hub::WorldHub;
use id_worlds::world_session::{
    AngularRateSample, AngularRateSampleError, Inbound, SessionIo, WorldService, run_session,
};
use proptest::prelude::*;

struct OneShotIo {
    inbound: VecDeque<Inbound>,
    outbound: Vec<String>,
}

impl OneShotIo {
    fn new(frame: String) -> Self {
        Self {
            inbound: VecDeque::from(vec![Inbound::Text(frame)]),
            outbound: Vec::new(),
        }
    }
}

impl SessionIo for OneShotIo {
    fn recv(&mut self) -> impl std::future::Future<Output = Inbound> + Send {
        let next = self.inbound.pop_front().unwrap_or(Inbound::Closed);
        std::future::ready(next)
    }

    fn send(&mut self, frame: String) -> impl std::future::Future<Output = bool> + Send {
        self.outbound.push(frame);
        std::future::ready(true)
    }
}

fn finite_rate() -> impl Strategy<Value = f64> {
    prop::num::f64::NORMAL | prop::num::f64::ZERO | prop::num::f64::SUBNORMAL
}

fn non_finite_rate() -> impl Strategy<Value = f64> {
    prop_oneof![Just(f64::NAN), Just(f64::INFINITY), Just(f64::NEG_INFINITY),]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// `AngularRateSample::new` accepts any triple of finite rates and
    /// preserves all three axes plus the monotonic microsecond timestamp.
    #[test]
    fn angular_rate_sample_accepts_finite_values_and_preserves_accessors(
        x in finite_rate(),
        y in finite_rate(),
        z in finite_rate(),
        elapsed_us in any::<u64>(),
    ) {
        let sample = AngularRateSample::new(x, y, z, elapsed_us)
            .map_err(|err| TestCaseError::fail(format!("finite rate rejected: {err}")))?;
        prop_assert_eq!(sample.x_rad_s(), x);
        prop_assert_eq!(sample.y_rad_s(), y);
        prop_assert_eq!(sample.z_rad_s(), z);
        prop_assert_eq!(sample.elapsed_since_activation_us(), elapsed_us);
        prop_assert_eq!(sample, sample);
    }

    /// `AngularRateSample::new` rejects `NaN`, `+inf`, and `-inf` on any of
    /// the three axes with `AngularRateSampleError::NonFiniteRate`.
    #[test]
    fn angular_rate_sample_rejects_any_non_finite_axis(
        a in finite_rate(),
        b in finite_rate(),
        bad in non_finite_rate(),
        axis in 0_u8..3,
        elapsed_us in any::<u64>(),
    ) {
        let (x, y, z) = match axis {
            0 => (bad, a, b),
            1 => (a, bad, b),
            _ => (a, b, bad),
        };
        let res = AngularRateSample::new(x, y, z, elapsed_us);
        prop_assert_eq!(res, Err(AngularRateSampleError::NonFiniteRate));
        prop_assert!(!format!("{}", AngularRateSampleError::NonFiniteRate).is_empty(), "assertion failed");
    }

    /// Refused `list_worlds` frames with any wrong credential emit an `error`
    /// reply cleanly through the session audit path without leaking secrets.
    #[test]
    fn session_audit_refuses_wrong_list_worlds_credential(
        wrong_secret in "[a-z0-9]{1,24}",
    ) {
        let expected = "wave36-hub-secret-99";
        prop_assume!(wrong_secret != expected);

        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(|err| TestCaseError::fail(format!("tokio runtime build failed: {err}")))?;
        rt.block_on(async move {
            let core = WorldCore::new("audit-tilt-world", WorldLimits::default())
                .map_err(|err| TestCaseError::fail(format!("WorldCore::new failed: {err}")))?;
            let hub = WorldHub::single(WorldService::new(
                WorldHandle::spawn(core),
                Some(expected.to_owned()),
            ));
            let frame = serde_json::json!({
                "type": "list_worlds",
                "admin_token": wrong_secret,
            })
            .to_string();
            let mut io = OneShotIo::new(frame);

            run_session(&hub, &mut io).await;

            prop_assert_eq!(io.outbound.len(), 1);
            let reply: serde_json::Value = serde_json::from_str(&io.outbound[0])
                .map_err(|err| TestCaseError::fail(format!("invalid json reply: {err}")))?;
            prop_assert_eq!(reply["type"].as_str(), Some("error"));
            prop_assert!(!io.outbound[0].contains(expected));
            Ok(())
        })?;
    }
}
