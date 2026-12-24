//! Transport suitability: an app's `[platforms.transport]` declaration
//! and the pure transport pre-flight over it (#21549, IDEA-0596).
//!
//! Join-time carrier security tiers (#18621) answer *may this carrier
//! join at all*. This module answers a different question before a
//! client joins: *will this carrier feel right for this app?* A
//! real-time world reached by a REST client polling once a second is
//! allowed, but it will feel broken, and the client should hear so,
//! with the better carriers it could use instead.
//!
//! The declaration is additive and optional: an app with no
//! `[platforms.transport]` block gets no transport warnings. Everything
//! here is advisory except one case: a carrier below the app's declared
//! minimum carrier tier is reported as blocking, mirroring the
//! join-time tiers.
//!
//! ```toml
//! [platforms.transport]
//! latency_class = "realtime"
//! target_tick_hz = 20
//! max_comfortable_rtt_ms = 150
//! min_carrier_tier = 2
//! supports_asymmetric = false
//! preferred_carriers = ["quic", "ws"]
//! degraded_carriers = ["poll"]
//! degraded_warning = "Polling makes movement stutter; use a WebSocket or QUIC client."
//! ```

use std::collections::BTreeSet;
use std::fmt;

use serde::{Deserialize, Serialize};

/// The highest carrier security tier (#18621: `3` is mutually
/// authenticated end to end).
pub const MAX_CARRIER_TIER: u8 = 3;
/// The highest declarable target tick rate, in hertz.
pub const MAX_TICK_HZ: u32 = 1000;
/// The highest declarable comfortable round trip, in milliseconds.
pub const MAX_COMFORTABLE_RTT_MS: u32 = 60_000;
/// The longest `degraded_warning`, in characters.
pub const MAX_WARNING_CHARS: usize = 280;

/// How quickly an app needs updates to reach its clients.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum LatencyClass {
    /// Continuous shared state, such as movement or physics.
    Realtime,
    /// People react to each other within a second or so, such as chat.
    Interactive,
    /// Moves or turns, where a few seconds' delay is fine.
    TurnBased,
    /// Nothing waits on delivery, such as a mailbox or a feed.
    Async,
}

impl LatencyClass {
    /// Whether polling makes this app feel broken.
    #[must_use]
    pub const fn needs_push(self) -> bool {
        matches!(self, Self::Realtime | Self::Interactive)
    }
}

/// How updates reach a client, from least to most capable.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum DeliveryCarrier {
    /// The client polls a REST endpoint.
    #[serde(rename = "poll")]
    Poll,
    /// Server-sent events: the server pushes, the client sends by request.
    #[serde(rename = "sse")]
    Sse,
    /// A WebSocket: both directions over one connection.
    #[serde(rename = "ws")]
    WebSocket,
    /// QUIC streams, such as Iroh.
    #[serde(rename = "quic")]
    Quic,
}

impl DeliveryCarrier {
    /// Every carrier, most capable first.
    pub const BEST_FIRST: [Self; 4] = [Self::Quic, Self::WebSocket, Self::Sse, Self::Poll];

    /// The carrier as it is spelled in `app.toml` and on the wire.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Poll => "poll",
            Self::Sse => "sse",
            Self::WebSocket => "ws",
            Self::Quic => "quic",
        }
    }

    /// Whether the server can push to the client on this carrier.
    #[must_use]
    pub const fn pushes(self) -> bool {
        !matches!(self, Self::Poll)
    }

    /// Whether the client can also send on the same connection.
    #[must_use]
    pub const fn bidirectional(self) -> bool {
        matches!(self, Self::WebSocket | Self::Quic)
    }
}

impl fmt::Display for DeliveryCarrier {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// An app's `[platforms.transport]` declaration.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TransportSuitability {
    /// How quickly the app needs updates to reach its clients.
    pub latency_class: LatencyClass,
    /// The app's simulation or update rate, in hertz.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target_tick_hz: Option<u32>,
    /// The round trip above which the app starts to feel slow, in
    /// milliseconds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_comfortable_rtt_ms: Option<u32>,
    /// The lowest carrier security tier (#18621, `0` to `3`) the app
    /// accepts. A carrier below it is reported as blocking.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min_carrier_tier: Option<u8>,
    /// Whether the app works with server push plus occasional client
    /// requests (server-sent events), rather than needing both
    /// directions on one connection.
    #[serde(default)]
    pub supports_asymmetric: bool,
    /// Carriers the app recommends, best first. Empty means any carrier
    /// that suits the latency class.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub preferred_carriers: Vec<DeliveryCarrier>,
    /// Carriers that work but feel degraded for this app.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub degraded_carriers: Vec<DeliveryCarrier>,
    /// What a client on a degraded carrier is told.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub degraded_warning: Option<String>,
}

/// Why a `[platforms.transport]` declaration is refused.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TransportDeclarationError(String);

impl fmt::Display for TransportDeclarationError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "[platforms.transport]: {}", self.0)
    }
}

impl std::error::Error for TransportDeclarationError {}

fn refuse(message: impl Into<String>) -> TransportDeclarationError {
    TransportDeclarationError(message.into())
}

impl TransportSuitability {
    /// Checks the declaration's ranges and lists.
    ///
    /// # Errors
    ///
    /// A tick rate outside 1 to 1000 Hz, a comfortable round trip
    /// outside 1 to 60 000 ms, a carrier tier above 3, a repeated
    /// carrier, a carrier both preferred and degraded, a tick rate on an
    /// async app, or an empty, overlong or multi-line degraded warning.
    pub fn validate(&self) -> Result<(), TransportDeclarationError> {
        if let Some(hz) = self.target_tick_hz {
            if !(1..=MAX_TICK_HZ).contains(&hz) {
                return Err(refuse(format!(
                    "target_tick_hz must be 1 to {MAX_TICK_HZ}, not {hz}"
                )));
            }
            if self.latency_class == LatencyClass::Async {
                return Err(refuse("an async app declares no target_tick_hz"));
            }
        }
        if let Some(rtt) = self.max_comfortable_rtt_ms
            && !(1..=MAX_COMFORTABLE_RTT_MS).contains(&rtt)
        {
            return Err(refuse(format!(
                "max_comfortable_rtt_ms must be 1 to {MAX_COMFORTABLE_RTT_MS}, not {rtt}"
            )));
        }
        if let Some(tier) = self.min_carrier_tier
            && tier > MAX_CARRIER_TIER
        {
            return Err(refuse(format!(
                "min_carrier_tier must be 0 to {MAX_CARRIER_TIER}, not {tier}"
            )));
        }
        let preferred = distinct(&self.preferred_carriers, "preferred_carriers")?;
        let degraded = distinct(&self.degraded_carriers, "degraded_carriers")?;
        if let Some(both) = preferred.intersection(&degraded).next() {
            return Err(refuse(format!(
                "carrier {both} is both preferred and degraded"
            )));
        }
        if let Some(warning) = &self.degraded_warning {
            let chars = warning.chars().count();
            if warning.trim().is_empty() || chars > MAX_WARNING_CHARS {
                return Err(refuse(format!(
                    "degraded_warning must be 1 to {MAX_WARNING_CHARS} characters"
                )));
            }
            if warning.chars().any(char::is_control) {
                return Err(refuse("degraded_warning must be one line of plain text"));
            }
        }
        Ok(())
    }
}

fn distinct(
    carriers: &[DeliveryCarrier],
    field: &str,
) -> Result<BTreeSet<DeliveryCarrier>, TransportDeclarationError> {
    let mut seen = BTreeSet::new();
    for carrier in carriers {
        if !seen.insert(*carrier) {
            return Err(refuse(format!("{field} lists {carrier} twice")));
        }
    }
    Ok(seen)
}

/// What a client knows about how it would reach the app.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ClientTransport {
    /// The carrier the client would use.
    pub carrier: DeliveryCarrier,
    /// How often the client polls, in milliseconds, when it polls.
    pub poll_interval_ms: Option<u32>,
    /// The measured or expected round trip, in milliseconds.
    pub rtt_ms: Option<u32>,
    /// The carrier's security tier (#18621), when known.
    pub carrier_tier: Option<u8>,
}

/// What a transport warning is about.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum TransportWarningKind {
    /// The client polls an app that needs push.
    PollingLatency,
    /// The client polls less often than the app ticks.
    PollSlowerThanTick,
    /// Server push alone cannot provide simultaneous updates in both directions.
    AsymmetricCarrier,
    /// The round trip is above what the app finds comfortable.
    RttAboveComfort,
    /// The app lists the client's carrier as degraded.
    DegradedCarrier,
    /// The carrier is below the app's minimum carrier tier.
    BelowMinTier,
}

/// One pre-flight finding about the client's transport.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct TransportWarning {
    /// What the warning is about.
    pub kind: TransportWarningKind,
    /// A sentence the client can show the person.
    pub message: String,
    /// True when the client should not join on this carrier.
    pub blocking: bool,
}

/// The result of [`transport_preflight`].
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct TransportPreflight {
    /// Findings, in [`TransportWarningKind`] order.
    pub warnings: Vec<TransportWarning>,
    /// Better carriers for this app, best first. Empty when the client's
    /// carrier already suits the app.
    pub upgrade_hints: Vec<DeliveryCarrier>,
}

impl TransportPreflight {
    /// True when any warning is blocking.
    #[must_use]
    pub fn blocks(&self) -> bool {
        self.warnings.iter().any(|warning| warning.blocking)
    }
}

/// Compares a client's transport with an app's declaration.
///
/// The function is pure and total. It never refuses a join by itself:
/// [`TransportPreflight::blocks`] reports the one blocking case (a
/// carrier below the minimum tier), and the caller decides.
#[must_use]
pub fn transport_preflight(
    declared: &TransportSuitability,
    client: &ClientTransport,
) -> TransportPreflight {
    let mut warnings = Vec::new();
    let carrier = client.carrier;
    if !carrier.pushes() && declared.latency_class.needs_push() {
        warnings.push(TransportWarning {
            kind: TransportWarningKind::PollingLatency,
            message: format!(
                "This app is {}; polling will feel slow. A client that receives pushed updates \
                 will work better.",
                latency_words(declared.latency_class)
            ),
            blocking: false,
        });
    }
    if !carrier.pushes()
        && let (Some(interval), Some(hz)) = (client.poll_interval_ms, declared.target_tick_hz)
        && u64::from(interval) * u64::from(hz) > 1000
    {
        warnings.push(TransportWarning {
            kind: TransportWarningKind::PollSlowerThanTick,
            message: format!(
                "Polling every {interval} ms misses updates from an app that ticks {hz} times a \
                 second."
            ),
            blocking: false,
        });
    }
    if carrier == DeliveryCarrier::Sse
        && declared.latency_class.needs_push()
        && !declared.supports_asymmetric
    {
        warnings.push(TransportWarning {
            kind: TransportWarningKind::AsymmetricCarrier,
            message: "This app needs two-way updates on the same connection. Server-sent events only send updates to the client; use a WebSocket or QUIC client.".to_owned(),
            blocking: false,
        });
    }
    if let (Some(rtt), Some(comfortable)) = (client.rtt_ms, declared.max_comfortable_rtt_ms)
        && rtt > comfortable
    {
        warnings.push(TransportWarning {
            kind: TransportWarningKind::RttAboveComfort,
            message: format!(
                "A {rtt} ms round trip is above the {comfortable} ms this app is comfortable with."
            ),
            blocking: false,
        });
    }
    if declared.degraded_carriers.contains(&carrier) {
        warnings.push(TransportWarning {
            kind: TransportWarningKind::DegradedCarrier,
            message: declared.degraded_warning.clone().unwrap_or_else(|| {
                format!("This app works over {carrier}, but it says the experience is degraded.")
            }),
            blocking: false,
        });
    }
    if let (Some(tier), Some(minimum)) = (client.carrier_tier, declared.min_carrier_tier)
        && tier < minimum
    {
        warnings.push(TransportWarning {
            kind: TransportWarningKind::BelowMinTier,
            message: format!(
                "This carrier's security tier is {tier}; the app needs tier {minimum} or higher."
            ),
            blocking: true,
        });
    }
    let wants_better = warnings
        .iter()
        .any(|warning| warning.kind != TransportWarningKind::BelowMinTier);
    let upgrade_hints = if wants_better {
        better_carriers(declared, carrier)
    } else {
        Vec::new()
    };
    TransportPreflight {
        warnings,
        upgrade_hints,
    }
}

/// Carriers more capable than `current` that suit the app, best first:
/// the app's preferred carriers when it names any, otherwise every push
/// carrier, leaving out degraded carriers and, for an app that needs
/// both directions, server-sent events.
fn better_carriers(
    declared: &TransportSuitability,
    current: DeliveryCarrier,
) -> Vec<DeliveryCarrier> {
    let candidates: Vec<DeliveryCarrier> = if declared.preferred_carriers.is_empty() {
        DeliveryCarrier::BEST_FIRST.to_vec()
    } else {
        declared.preferred_carriers.clone()
    };
    candidates
        .into_iter()
        .filter(|carrier| *carrier > current && carrier.pushes())
        .filter(|carrier| !declared.degraded_carriers.contains(carrier))
        .filter(|carrier| carrier.bidirectional() || declared.supports_asymmetric)
        .collect()
}

const fn latency_words(class: LatencyClass) -> &'static str {
    match class {
        LatencyClass::Realtime => "real-time",
        LatencyClass::Interactive => "interactive",
        LatencyClass::TurnBased => "turn-based",
        LatencyClass::Async => "asynchronous",
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    fn realtime() -> TransportSuitability {
        toml::from_str(
            r#"
latency_class = "realtime"
target_tick_hz = 20
max_comfortable_rtt_ms = 150
min_carrier_tier = 2
preferred_carriers = ["quic", "ws"]
degraded_carriers = ["poll"]
degraded_warning = "Polling makes movement stutter."
"#,
        )
        .unwrap()
    }

    const fn client(carrier: DeliveryCarrier) -> ClientTransport {
        ClientTransport {
            carrier,
            poll_interval_ms: None,
            rtt_ms: None,
            carrier_tier: None,
        }
    }

    fn kinds(report: &TransportPreflight) -> Vec<TransportWarningKind> {
        report.warnings.iter().map(|warning| warning.kind).collect()
    }

    #[test]
    fn declaration_parses_and_validates() {
        let declared = realtime();
        declared.validate().unwrap();
        assert_eq!(declared.latency_class, LatencyClass::Realtime);
        assert_eq!(
            declared.preferred_carriers,
            vec![DeliveryCarrier::Quic, DeliveryCarrier::WebSocket]
        );
        let minimal: TransportSuitability = toml::from_str("latency_class = \"async\"").unwrap();
        minimal.validate().unwrap();
        assert!(!minimal.supports_asymmetric);
    }

    #[test]
    fn unknown_fields_and_carriers_do_not_parse() {
        assert!(
            toml::from_str::<TransportSuitability>("latency_class = \"realtime\"\nspeed = 1")
                .is_err()
        );
        assert!(
            toml::from_str::<TransportSuitability>(
                "latency_class = \"realtime\"\npreferred_carriers = [\"carrier-pigeon\"]"
            )
            .is_err()
        );
        assert!(toml::from_str::<TransportSuitability>("latency_class = \"fast\"").is_err());
        assert!(toml::from_str::<TransportSuitability>("target_tick_hz = 20").is_err());
    }

    #[test]
    fn validation_refuses_bad_ranges_and_lists() {
        let mut bad = realtime();
        bad.target_tick_hz = Some(0);
        assert!(bad.validate().is_err());
        bad.target_tick_hz = Some(MAX_TICK_HZ + 1);
        assert!(bad.validate().is_err());

        let mut bad = realtime();
        bad.max_comfortable_rtt_ms = Some(0);
        assert!(bad.validate().is_err());

        let mut bad = realtime();
        bad.min_carrier_tier = Some(MAX_CARRIER_TIER + 1);
        assert!(bad.validate().is_err());

        let mut bad = realtime();
        bad.preferred_carriers = vec![DeliveryCarrier::Quic, DeliveryCarrier::Quic];
        assert!(bad.validate().is_err());

        let mut bad = realtime();
        bad.degraded_carriers = vec![DeliveryCarrier::WebSocket];
        assert!(
            bad.validate()
                .unwrap_err()
                .to_string()
                .contains("both preferred and degraded")
        );

        let mut bad = realtime();
        bad.degraded_warning = Some("   ".to_owned());
        assert!(bad.validate().is_err());
        bad.degraded_warning = Some("x".repeat(MAX_WARNING_CHARS + 1));
        assert!(bad.validate().is_err());
        bad.degraded_warning = Some("two\nlines".to_owned());
        assert!(bad.validate().is_err());

        let mut bad: TransportSuitability = toml::from_str("latency_class = \"async\"").unwrap();
        bad.target_tick_hz = Some(1);
        assert!(bad.validate().is_err());
    }

    #[test]
    fn polling_a_realtime_app_warns_and_hints_upgrades() {
        let declared = realtime();
        let report = transport_preflight(
            &declared,
            &ClientTransport {
                carrier: DeliveryCarrier::Poll,
                poll_interval_ms: Some(1000),
                rtt_ms: Some(80),
                carrier_tier: Some(2),
            },
        );
        assert_eq!(
            kinds(&report),
            vec![
                TransportWarningKind::PollingLatency,
                TransportWarningKind::PollSlowerThanTick,
                TransportWarningKind::DegradedCarrier,
            ]
        );
        assert_eq!(
            report.warnings[2].message,
            "Polling makes movement stutter."
        );
        assert!(!report.blocks());
        assert_eq!(
            report.upgrade_hints,
            vec![DeliveryCarrier::Quic, DeliveryCarrier::WebSocket]
        );
    }

    #[test]
    fn a_suitable_carrier_gets_no_warnings_or_hints() {
        let report = transport_preflight(
            &realtime(),
            &ClientTransport {
                carrier: DeliveryCarrier::Quic,
                poll_interval_ms: None,
                rtt_ms: Some(40),
                carrier_tier: Some(3),
            },
        );
        assert_eq!(report, TransportPreflight::default());
    }

    #[test]
    fn polling_fast_enough_still_gets_the_latency_warning_only() {
        let mut declared = realtime();
        declared.degraded_carriers.clear();
        let report = transport_preflight(
            &declared,
            &ClientTransport {
                poll_interval_ms: Some(50),
                ..client(DeliveryCarrier::Poll)
            },
        );
        assert_eq!(kinds(&report), vec![TransportWarningKind::PollingLatency]);
    }

    #[test]
    fn turn_based_and_async_apps_accept_polling() {
        for class in [LatencyClass::TurnBased, LatencyClass::Async] {
            let declared = TransportSuitability {
                latency_class: class,
                target_tick_hz: None,
                max_comfortable_rtt_ms: None,
                min_carrier_tier: None,
                supports_asymmetric: false,
                preferred_carriers: Vec::new(),
                degraded_carriers: Vec::new(),
                degraded_warning: None,
            };
            let report = transport_preflight(&declared, &client(DeliveryCarrier::Poll));
            assert_eq!(report, TransportPreflight::default());
        }
    }

    #[test]
    fn server_sent_events_are_hinted_only_to_asymmetric_apps() {
        let mut declared: TransportSuitability =
            toml::from_str("latency_class = \"interactive\"").unwrap();
        let report = transport_preflight(&declared, &client(DeliveryCarrier::Poll));
        assert_eq!(
            report.upgrade_hints,
            vec![DeliveryCarrier::Quic, DeliveryCarrier::WebSocket]
        );
        declared.supports_asymmetric = true;
        let report = transport_preflight(&declared, &client(DeliveryCarrier::Poll));
        assert_eq!(
            report.upgrade_hints,
            vec![
                DeliveryCarrier::Quic,
                DeliveryCarrier::WebSocket,
                DeliveryCarrier::Sse
            ]
        );
    }

    #[test]
    fn current_sse_warns_only_when_a_live_app_needs_two_way_updates() {
        let mut declared = realtime();
        for class in [LatencyClass::Realtime, LatencyClass::Interactive] {
            declared.latency_class = class;
            let report = transport_preflight(&declared, &client(DeliveryCarrier::Sse));
            assert_eq!(
                kinds(&report),
                vec![TransportWarningKind::AsymmetricCarrier]
            );
            assert_eq!(
                report.upgrade_hints,
                vec![DeliveryCarrier::Quic, DeliveryCarrier::WebSocket]
            );
            assert!(!report.blocks());
            assert_eq!(
                serde_json::to_value(&report.warnings[0]).unwrap()["kind"],
                "asymmetric_carrier"
            );
        }

        declared.preferred_carriers = vec![DeliveryCarrier::WebSocket];
        let report = transport_preflight(&declared, &client(DeliveryCarrier::Sse));
        assert_eq!(report.upgrade_hints, vec![DeliveryCarrier::WebSocket]);

        declared.supports_asymmetric = true;
        let report = transport_preflight(&declared, &client(DeliveryCarrier::Sse));
        assert_eq!(report, TransportPreflight::default());

        declared.supports_asymmetric = false;
        declared.target_tick_hz = None;
        for class in [LatencyClass::TurnBased, LatencyClass::Async] {
            declared.latency_class = class;
            let report = transport_preflight(&declared, &client(DeliveryCarrier::Sse));
            assert_eq!(report, TransportPreflight::default());
        }
    }

    #[test]
    fn high_rtt_on_a_good_carrier_hints_only_better_carriers() {
        let report = transport_preflight(
            &realtime(),
            &ClientTransport {
                rtt_ms: Some(400),
                ..client(DeliveryCarrier::WebSocket)
            },
        );
        assert_eq!(kinds(&report), vec![TransportWarningKind::RttAboveComfort]);
        assert_eq!(report.upgrade_hints, vec![DeliveryCarrier::Quic]);
    }

    #[test]
    fn below_the_minimum_tier_blocks_without_hints() {
        let report = transport_preflight(
            &realtime(),
            &ClientTransport {
                carrier_tier: Some(0),
                ..client(DeliveryCarrier::Quic)
            },
        );
        assert_eq!(kinds(&report), vec![TransportWarningKind::BelowMinTier]);
        assert!(report.blocks());
        assert!(report.upgrade_hints.is_empty());
    }

    #[test]
    fn declaration_round_trips_through_json() {
        let declared = realtime();
        let json = serde_json::to_value(&declared).unwrap();
        assert_eq!(
            json["preferred_carriers"],
            serde_json::json!(["quic", "ws"])
        );
        assert_eq!(json["latency_class"], "realtime");
        let back: TransportSuitability = serde_json::from_value(json).unwrap();
        assert_eq!(back, declared);
        let minimal: TransportSuitability = toml::from_str("latency_class = \"async\"").unwrap();
        assert_eq!(
            serde_json::to_value(&minimal).unwrap(),
            serde_json::json!({"latency_class": "async", "supports_asymmetric": false})
        );
    }
}
