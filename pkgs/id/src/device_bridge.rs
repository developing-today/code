//! MQTT device bridge PoC for `id.device.v1` (#2343).
//!
//! **This module is a labelled proof of concept, not the permanent
//! feature.** It proves the topic contract and the bridge semantics against
//! an in-memory fake transport; it speaks no real MQTT and must not be
//! mistaken for production firmware or a production bridge. The written
//! schema lives in
//! `docs/2026-11-09T05-00-00Z_feature_mqtt_device_bridge_id_device_v1/`.
//!
//! The contract, settled by #5901 and specified by #2343:
//!
//! * One connection per device, one topic prefix per world:
//!   `<prefix>/{manifest,wants,cap/result,surface,events}`.
//! * The manifest is the only retained document. A retained `wants` replays
//!   a stale request, so the bridge rejects it.
//! * Wire bounds match the host protocol: 64 KiB `wants` documents and
//!   events, 8 KiB request args ([`id_caps::world_caps`] constants).
//! * Authentication is fail-closed: unknown device or wrong credential
//!   refuses the connection, and nothing is published or delivered.
//! * Firmware stays in the closed subset: `device.info`, small
//!   `screen`/`text`, a closed `form.*` subset, `loc.position` when GNSS is
//!   present, and key/encoder events. A rotary encoder reports as a `Key`
//!   event with a signed `delta` in `args`.
//!
//! [`id_core`]: ../../id_core/index.html

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use anyhow::{Context, Result, bail, ensure};

use id_caps::world_caps::{self, DeviceManifest, MAX_ARGS_BYTES, MAX_EVENT_BYTES, MAX_WANTS_BYTES};

/// Protocol marker published alongside every PoC document.
pub const PROTOCOL_VERSION: &str = "id.device.v1";
/// Recommended minimum `time.tick` interval for the device path, in
/// milliseconds: 1 Hz keeps the radio duty cycle low enough to avoid wake
/// storms on ESP32-class hardware (#2343).
pub const MIN_TIME_TICK_MS: u64 = 1_000;
/// First reconnect delay, in milliseconds.
pub const RECONNECT_BASE_MS: u64 = 500;
/// Reconnect delay ceiling, in milliseconds.
pub const RECONNECT_CAP_MS: u64 = 30_000;
/// Default capacity for the fake-device conformance journal. This is a
/// test-model setting, not an ESP32 firmware memory budget.
pub const FAKE_DEVICE_JOURNAL_CAPACITY: usize = 64;

/// Sequence interval the transport must surface after local journal loss.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct JournalGapSignal {
    /// First sequence that was dropped from the device journal.
    pub first_missing_sequence: u64,
    /// Last consecutive sequence that was dropped.
    pub last_missing_sequence: u64,
}

impl JournalGapSignal {
    /// Inclusive count of consecutive dropped journal sequences.
    ///
    /// Returns `0` if `last_missing_sequence < first_missing_sequence` and
    /// saturates at `u64::MAX` for full-range spans.
    #[must_use]
    pub const fn missing_count(&self) -> u64 {
        if self.last_missing_sequence < self.first_missing_sequence {
            0
        } else {
            (self.last_missing_sequence - self.first_missing_sequence).saturating_add(1)
        }
    }
}

/// Reconnect delay for a 0-based attempt: exponential backoff from
/// [`RECONNECT_BASE_MS`] capped at [`RECONNECT_CAP_MS`].
#[must_use]
pub fn backoff_delay_ms(attempt: u32) -> u64 {
    let shift = attempt.min(16);
    RECONNECT_BASE_MS
        .saturating_mul(1_u64 << shift)
        .min(RECONNECT_CAP_MS)
}

/// The five topics of one device under one world prefix.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeviceTopics {
    /// Retained device manifest, published on connect.
    pub manifest: String,
    /// Host-bound wants document. Never retained.
    pub wants: String,
    /// Bridge-bound capability result or refusal.
    pub result: String,
    /// Host-bound surface document.
    pub surface: String,
    /// Device-bound event stream.
    pub events: String,
}

/// Build the topic set for `prefix` (the per-world prefix).
#[must_use]
pub fn topics(prefix: &str) -> DeviceTopics {
    DeviceTopics {
        manifest: format!("{prefix}/manifest"),
        wants: format!("{prefix}/wants"),
        result: format!("{prefix}/cap/result"),
        surface: format!("{prefix}/surface"),
        events: format!("{prefix}/events"),
    }
}

/// Device credential presented at connect time.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Credential {
    /// Device id; also the last segment of the world prefix.
    pub device_id: String,
    /// Per-device secret, provisioned out of band (#5901: TLS plus
    /// per-device credentials).
    pub token: String,
}

/// Fail-closed authenticator: only provisioned `(device_id, token)` pairs
/// connect. Anything else is refused before any publish or delivery.
#[derive(Clone, Debug, Default)]
pub struct Authenticator {
    provisioned: BTreeMap<String, String>,
}

impl Authenticator {
    /// Empty authenticator; provision devices before connecting.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Provision one device id with its secret.
    pub fn provision(&mut self, device_id: &str, token: &str) {
        self.provisioned
            .insert(device_id.to_owned(), token.to_owned());
    }

    /// Revoke a provisioned device secret, returning `true` if the device was
    /// previously provisioned.
    pub fn revoke(&mut self, device_id: &str) -> bool {
        self.provisioned.remove(device_id).is_some()
    }

    /// Number of currently provisioned devices.
    #[must_use]
    pub fn len(&self) -> usize {
        self.provisioned.len()
    }

    /// Whether no devices are currently provisioned.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.provisioned.is_empty()
    }

    /// Check a credential. The comparison is exact; failure carries no
    /// oracle about which half was wrong.
    ///
    /// # Errors
    ///
    /// Fails closed on unknown devices and wrong tokens.
    pub fn authenticate(&self, credential: &Credential) -> Result<()> {
        match self.provisioned.get(&credential.device_id) {
            Some(expected) if expected == &credential.token => Ok(()),
            _ => bail!("authentication failed for device"),
        }
    }
}

/// Why the bridge refused a request.
///
/// Oversize args never surface here: `parse_wants` rejects an over-bound
/// document before evaluation, the same boundary as the host path.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Refusal {
    /// Machine-readable code (`unknown_cap`, `cap_denied`, `failed`).
    pub code: String,
    /// Human-readable reason.
    pub reason: String,
}

/// The bridge verdict for one wants request: a result value or a refusal
/// (`unknown_cap`, `cap_denied`, `failed`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Verdict {
    /// The capability ran; the value is the host result document.
    Result(serde_json::Value),
    /// The capability was refused with web-equivalent semantics.
    Refused(Refusal),
}

/// Host-side bridge: evaluates wants documents against the granted set with
/// the same refusal vocabulary as the web path.
#[derive(Clone, Debug)]
pub struct Bridge {
    allowed: BTreeSet<String>,
}

impl Bridge {
    /// Build a bridge over the granted capability names.
    #[must_use]
    pub fn new(allowed: BTreeSet<String>) -> Self {
        Self { allowed }
    }

    /// Evaluate a `wants` document body, returning one verdict per request
    /// in document order. Subscriptions are acknowledged without verdicts;
    /// unknown capabilities and ungranted names are refused, never run.
    ///
    /// # Errors
    ///
    /// Fails on malformed or over-bound wants documents.
    pub fn evaluate_wants(&self, body: &str) -> Result<Vec<(String, Verdict)>> {
        let wants = world_caps::parse_wants(body).context("bridge rejects malformed wants")?;
        let mut verdicts = Vec::with_capacity(wants.requests.len());
        for request in &wants.requests {
            // Note: `parse_wants` already enforces `MAX_ARGS_BYTES` per
            // request, so oversize args reject the whole document before
            // evaluation — the same boundary as the host path.
            let verdict = if !world_caps::is_known(&request.cap) {
                Verdict::Refused(Refusal {
                    code: "unknown_cap".to_owned(),
                    reason: format!("capability {} is not in the catalog", request.cap),
                })
            } else if !self.allowed.contains(&request.cap) {
                Verdict::Refused(Refusal {
                    code: "cap_denied".to_owned(),
                    reason: format!("no grant for {}", request.cap),
                })
            } else {
                Verdict::Result(serde_json::json!({
                    "id": request.id,
                    "cap": request.cap,
                    "ok": true,
                }))
            };
            verdicts.push((request.id.clone(), verdict));
        }
        Ok(verdicts)
    }
}

/// Error kinds of the fake in-memory transport.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BrokerError {
    /// Authentication refused the connection.
    AuthDenied,
    /// A `wants` publish set the retained flag: a retained wants would
    /// replay a stale request to the next subscriber.
    RetainedWants,
    /// A document exceeded its wire bound.
    TooLarge(&'static str),
    /// A publish arrived from an unconnected device.
    NotConnected,
    /// The fake device exhausted its monotonic journal sequence space.
    JournalSequenceExhausted,
}

impl std::fmt::Display for BrokerError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::AuthDenied => write!(f, "authentication denied"),
            Self::RetainedWants => write!(f, "wants must never be retained"),
            Self::TooLarge(which) => write!(f, "{which} exceeds its wire bound"),
            Self::NotConnected => write!(f, "device is not connected"),
            Self::JournalSequenceExhausted => write!(f, "device journal sequence exhausted"),
        }
    }
}

impl std::error::Error for BrokerError {}

/// In-memory stand-in for the MQTT broker. It models exactly the semantics
/// the PoC needs to prove: retained manifest delivery, the retained-wants
/// ban, wire bounds, and fail-closed auth. A real transport replaces this
/// struct without touching [`Bridge`].
#[derive(Debug, Default)]
pub struct FakeBroker {
    auth: Authenticator,
    connected: BTreeSet<String>,
    /// The retained manifest per world prefix.
    retained_manifests: BTreeMap<String, String>,
    /// Wants bodies the bridge has received, in arrival order.
    pub received_wants: Vec<String>,
}

impl FakeBroker {
    /// Build a broker over an authenticator.
    #[must_use]
    pub fn new(auth: Authenticator) -> Self {
        Self {
            auth,
            connected: BTreeSet::new(),
            retained_manifests: BTreeMap::new(),
            received_wants: Vec::new(),
        }
    }

    /// Connect one device. Fails closed on bad credentials.
    ///
    /// # Errors
    ///
    /// [`BrokerError::AuthDenied`] on unknown device or wrong token.
    pub fn connect(&mut self, credential: &Credential) -> std::result::Result<(), BrokerError> {
        self.auth
            .authenticate(credential)
            .map_err(|_| BrokerError::AuthDenied)?;
        self.connected.insert(credential.device_id.clone());
        Ok(())
    }

    /// Disconnect one device. Journals nothing; the next connect republishes
    /// the manifest, which is the reconnect path the PoC exercises.
    pub fn disconnect(&mut self, device_id: &str) {
        self.connected.remove(device_id);
    }

    /// Number of devices currently connected to the broker.
    #[must_use]
    pub fn connected_count(&self) -> usize {
        self.connected.len()
    }

    /// Whether `device_id` currently has an active connection to the broker.
    #[must_use]
    pub fn is_connected(&self, device_id: &str) -> bool {
        self.connected.contains(device_id)
    }

    fn require_connected(&self, device_id: &str) -> std::result::Result<(), BrokerError> {
        if self.connected.contains(device_id) {
            Ok(())
        } else {
            Err(BrokerError::NotConnected)
        }
    }

    /// Publish a manifest (retained on connect).
    ///
    /// # Errors
    ///
    /// [`BrokerError::NotConnected`] or [`BrokerError::TooLarge`].
    pub fn publish_manifest(
        &mut self,
        device_id: &str,
        prefix: &str,
        manifest: &DeviceManifest,
    ) -> std::result::Result<(), BrokerError> {
        self.require_connected(device_id)?;
        let body = manifest.to_json().to_string();
        ensure_bound(&body, MAX_EVENT_BYTES, "manifest")?;
        self.retained_manifests.insert(prefix.to_owned(), body);
        Ok(())
    }

    /// Read back the retained manifest for a prefix, as a late subscriber
    /// would receive it.
    #[must_use]
    pub fn retained_manifest(&self, prefix: &str) -> Option<&str> {
        self.retained_manifests.get(prefix).map(String::as_str)
    }

    /// Publish a wants document. `retained = true` is refused: retaining a
    /// wants replays a stale request.
    ///
    /// # Errors
    ///
    /// [`BrokerError::RetainedWants`], [`BrokerError::NotConnected`], or
    /// [`BrokerError::TooLarge`].
    pub fn publish_wants(
        &mut self,
        device_id: &str,
        body: &str,
        retained: bool,
    ) -> std::result::Result<(), BrokerError> {
        self.require_connected(device_id)?;
        if retained {
            return Err(BrokerError::RetainedWants);
        }
        ensure_bound(body, MAX_WANTS_BYTES, "wants")?;
        // Bound-check the shape now so the bridge never sees a malformed
        // document; the bridge re-parses authoritatively.
        world_caps::parse_wants(body).map_err(|_| BrokerError::TooLarge("wants"))?;
        self.received_wants.push(body.to_owned());
        Ok(())
    }
}

fn ensure_bound(
    body: &str,
    bound: usize,
    which: &'static str,
) -> std::result::Result<(), BrokerError> {
    if body.len() > bound {
        return Err(BrokerError::TooLarge(which));
    }
    Ok(())
}

/// Fake constrained device: journals locally, enforces the minimum tick,
/// and reconnects with capped exponential backoff.
#[derive(Debug)]
pub struct FakeDevice {
    /// Device id; also used as the credential identity.
    pub device_id: String,
    /// World prefix this device publishes under.
    pub prefix: String,
    manifest: DeviceManifest,
    /// Bounded device-side journal: every locally recorded event, oldest
    /// first. This models the store-and-forward and gap-signalling
    /// invariant for the future firmware; it is not production storage.
    pub journal: VecDeque<String>,
    journal_sequences: VecDeque<u64>,
    journal_capacity: usize,
    next_journal_sequence: u64,
    pending_gap_signal: Option<JournalGapSignal>,
    /// Gap surfaced by the most recent successful reconnect, if overflow
    /// dropped events while the fake device was offline.
    pub last_reconnect_gap: Option<JournalGapSignal>,
    /// Last tick timestamp, in milliseconds.
    last_tick_ms: Option<u64>,
    /// Consecutive failed connect attempts (drives backoff).
    failed_attempts: u32,
    connected: bool,
}

impl FakeDevice {
    /// Build a fake device with its manifest.
    #[must_use]
    pub fn new(device_id: &str, prefix: &str, manifest: DeviceManifest) -> Self {
        Self {
            device_id: device_id.to_owned(),
            prefix: prefix.to_owned(),
            manifest,
            journal: VecDeque::with_capacity(FAKE_DEVICE_JOURNAL_CAPACITY),
            journal_sequences: VecDeque::with_capacity(FAKE_DEVICE_JOURNAL_CAPACITY),
            journal_capacity: FAKE_DEVICE_JOURNAL_CAPACITY,
            next_journal_sequence: 1,
            pending_gap_signal: None,
            last_reconnect_gap: None,
            last_tick_ms: None,
            failed_attempts: 0,
            connected: false,
        }
    }

    /// Build a fake device with a smaller journal capacity for conformance
    /// tests. The capacity is deliberately configurable so tests can force
    /// overflow without asserting an ESP32 flash/RAM sizing claim.
    ///
    /// # Errors
    ///
    /// Fails when `capacity` is zero.
    pub fn with_journal_capacity(
        device_id: &str,
        prefix: &str,
        manifest: DeviceManifest,
        capacity: usize,
    ) -> Result<Self> {
        ensure!(capacity > 0, "device journal capacity must be non-zero");
        Ok(Self {
            device_id: device_id.to_owned(),
            prefix: prefix.to_owned(),
            manifest,
            journal: VecDeque::with_capacity(capacity),
            journal_sequences: VecDeque::with_capacity(capacity),
            journal_capacity: capacity,
            next_journal_sequence: 1,
            pending_gap_signal: None,
            last_reconnect_gap: None,
            last_tick_ms: None,
            failed_attempts: 0,
            connected: false,
        })
    }

    /// Append one local event, dropping the oldest when the journal is
    /// full and extending the pending contiguous gap range.
    fn record_journal(&mut self, event: String) -> Result<()> {
        let sequence = self.next_journal_sequence;
        let next_sequence = sequence
            .checked_add(1)
            .context("device journal sequence exhausted")?;

        if self.journal.len() == self.journal_capacity {
            let _dropped_event = self
                .journal
                .pop_front()
                .context("device journal sequence queue diverged")?;
            let dropped_sequence = self
                .journal_sequences
                .pop_front()
                .context("device journal sequence queue diverged")?;
            match self.pending_gap_signal.as_mut() {
                Some(gap) if gap.last_missing_sequence.checked_add(1) == Some(dropped_sequence) => {
                    gap.last_missing_sequence = dropped_sequence;
                }
                _ => {
                    self.pending_gap_signal = Some(JournalGapSignal {
                        first_missing_sequence: dropped_sequence,
                        last_missing_sequence: dropped_sequence,
                    });
                }
            }
        }

        self.journal.push_back(event);
        self.journal_sequences.push_back(sequence);
        self.next_journal_sequence = next_sequence;
        Ok(())
    }

    /// Connect and publish the retained manifest.
    ///
    /// # Errors
    ///
    /// Propagates broker connect/publish failures; records failures for
    /// backoff.
    pub fn connect(
        &mut self,
        broker: &mut FakeBroker,
        credential: &Credential,
    ) -> std::result::Result<(), BrokerError> {
        self.last_reconnect_gap = None;
        match broker.connect(credential) {
            Ok(()) => {
                self.connected = true;
                self.failed_attempts = 0;
                broker.publish_manifest(&self.device_id, &self.prefix, &self.manifest)?;
                self.record_journal("connected".to_owned())
                    .map_err(|_| BrokerError::JournalSequenceExhausted)?;
                self.last_reconnect_gap = self.pending_gap_signal.take();
                Ok(())
            }
            Err(error) => {
                self.failed_attempts = self.failed_attempts.saturating_add(1);
                Err(error)
            }
        }
    }

    /// Delay before the next reconnect attempt.
    #[must_use]
    pub fn reconnect_delay_ms(&self) -> u64 {
        backoff_delay_ms(self.failed_attempts)
    }

    /// Whether the fake device currently believes it is connected to a broker.
    #[must_use]
    pub const fn is_connected(&self) -> bool {
        self.connected
    }

    /// Number of consecutive failed connect attempts driving reconnect backoff.
    #[must_use]
    pub const fn failed_attempts(&self) -> u32 {
        self.failed_attempts
    }

    /// Number of buffered events currently held in the local device journal.
    #[must_use]
    pub fn journal_len(&self) -> usize {
        self.journal.len()
    }

    /// Configured maximum event capacity of the local device journal.
    #[must_use]
    pub const fn journal_capacity(&self) -> usize {
        self.journal_capacity
    }

    /// Record one tick no faster than [`MIN_TIME_TICK_MS`].
    ///
    /// # Errors
    ///
    /// Fails when `now_ms` is sooner than the minimum interval after the
    /// previous tick.
    pub fn tick(&mut self, now_ms: u64) -> Result<()> {
        if let Some(last) = self.last_tick_ms {
            ensure!(
                now_ms.saturating_sub(last) >= MIN_TIME_TICK_MS,
                "tick sooner than minimum {MIN_TIME_TICK_MS}ms interval"
            );
        }
        self.record_journal(format!("tick:{now_ms}"))
            .context("device journal tick")?;
        self.last_tick_ms = Some(now_ms);
        Ok(())
    }

    /// Report a rotary-encoder step as a `Key` event with a signed delta.
    #[must_use]
    pub fn encoder_event(&self, key: &str, delta: i32) -> serde_json::Value {
        serde_json::json!({
            "protocol": PROTOCOL_VERSION,
            "kind": "Key",
            "key": key,
            "args": {"delta": delta},
        })
    }
}

/// Example manifest for the PoC fake device: pixel screen, keys plus
/// encoder, GNSS, no microphone or camera.
#[must_use]
pub fn example_manifest() -> DeviceManifest {
    DeviceManifest {
        display: serde_json::json!({"kind": "pixel", "width": 128, "height": 64, "colors": 1}),
        input: serde_json::json!({"keys": 8, "encoder": true, "pointer": false, "text_entry": "none"}),
        sensors: serde_json::json!({"gnss": {"accuracy_m": 5}, "microphone": false, "camera": false}),
        audio: serde_json::json!({"out": "pcm", "in": null}),
        network: serde_json::json!({"transport": "mqtt", "rtt_class": "slow"}),
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    fn provisioned() -> (Authenticator, Credential) {
        let mut auth = Authenticator::new();
        auth.provision("device-1", "token-1");
        (
            auth,
            Credential {
                device_id: "device-1".to_owned(),
                token: "token-1".to_owned(),
            },
        )
    }

    #[test]
    fn topics_follow_the_per_world_prefix() {
        let set = topics("worlds/abc/devices/device-1");
        assert_eq!(set.manifest, "worlds/abc/devices/device-1/manifest");
        assert_eq!(set.wants, "worlds/abc/devices/device-1/wants");
        assert_eq!(set.result, "worlds/abc/devices/device-1/cap/result");
        assert_eq!(set.surface, "worlds/abc/devices/device-1/surface");
        assert_eq!(set.events, "worlds/abc/devices/device-1/events");
    }

    #[test]
    fn manifest_is_retained_for_late_subscribers() {
        let (auth, cred) = provisioned();
        let mut broker = FakeBroker::new(auth);
        broker.connect(&cred).unwrap();
        let manifest = example_manifest();
        broker
            .publish_manifest("device-1", "worlds/abc", &manifest)
            .unwrap();
        let retained = broker.retained_manifest("worlds/abc").unwrap();
        let parsed = DeviceManifest::from_json(
            &serde_json::from_str(retained).expect("retained manifest is JSON"),
        )
        .unwrap();
        assert_eq!(parsed, manifest);
    }

    #[test]
    fn full_poc_flow_manifest_wants_result() {
        // Oracle: the #2343 acceptance flow — connect, retained manifest,
        // wants in, result out with web-equivalent refusal vocabulary.
        let (auth, cred) = provisioned();
        let mut broker = FakeBroker::new(auth);
        let mut device = FakeDevice::new("device-1", "worlds/abc", example_manifest());
        device.connect(&mut broker, &cred).unwrap();
        let wants = serde_json::json!({
            "v": 1,
            "subscribe": ["time.tick:1000"],
            "requests": [
                {"id": "r1", "cap": "device.info", "args": {}},
                {"id": "r2", "cap": "bogus.cap", "args": {}},
            ],
        })
        .to_string();
        broker.publish_wants("device-1", &wants, false).unwrap();
        let bridge = Bridge::new(BTreeSet::from(["device.info".to_owned()]));
        let verdicts = bridge.evaluate_wants(&broker.received_wants[0]).unwrap();
        assert_eq!(verdicts.len(), 2);
        assert!(matches!(verdicts[0].1, Verdict::Result(_)));
        match &verdicts[1].1 {
            Verdict::Refused(refusal) => assert_eq!(refusal.code, "unknown_cap"),
            Verdict::Result(_) => panic!("bogus.cap must be refused"),
        }
    }

    #[test]
    fn ungranted_known_cap_is_denied() {
        let bridge = Bridge::new(BTreeSet::new());
        let wants = r#"{"v": 1, "requests": [{"id": "r1", "cap": "device.info", "args": {}}]}"#;
        let verdicts = bridge.evaluate_wants(wants).unwrap();
        match &verdicts[0].1 {
            Verdict::Refused(refusal) => assert_eq!(refusal.code, "cap_denied"),
            Verdict::Result(_) => panic!("ungranted cap must be refused"),
        }
    }

    #[test]
    fn retained_wants_is_rejected() {
        let (auth, cred) = provisioned();
        let mut broker = FakeBroker::new(auth);
        broker.connect(&cred).unwrap();
        let wants = r#"{"v": 1, "requests": []}"#;
        let error = broker.publish_wants("device-1", wants, true).unwrap_err();
        assert_eq!(error, BrokerError::RetainedWants);
        assert_eq!(broker.received_wants, [] as [String; 0]);
    }

    #[test]
    fn oversize_wants_is_rejected() {
        let (auth, cred) = provisioned();
        let mut broker = FakeBroker::new(auth);
        broker.connect(&cred).unwrap();
        let big = "x".repeat(MAX_WANTS_BYTES + 1);
        let wants = format!(
            r#"{{"v": 1, "requests": [{{"id": "r1", "cap": "device.info", "args": "{big}"}}]}}"#
        );
        // Oversize at publish: the transport refuses before parsing.
        let error = broker.publish_wants("device-1", &wants, false).unwrap_err();
        assert_eq!(error, BrokerError::TooLarge("wants"));
    }

    #[test]
    fn oversize_args_rejects_the_whole_document_like_the_host() {
        // Oracle: the host `parse_wants` boundary — oversize args reject
        // the document at parse time, before any per-request evaluation.
        let bridge = Bridge::new(BTreeSet::from(["device.info".to_owned()]));
        // Args are a JSON object since #7929; an object whose serialized
        // form exceeds MAX_ARGS_BYTES trips the same parse-time bound.
        let big = "x".repeat(MAX_ARGS_BYTES);
        let wants = format!(
            r#"{{"v": 1, "requests": [{{"id": "r1", "cap": "device.info", "args": {{"pad": "{big}"}}}}]}}"#
        );
        assert!(wants.len() <= MAX_WANTS_BYTES);
        let error = bridge.evaluate_wants(&wants).unwrap_err();
        assert!(
            format!("{error:?}").contains("request args exceed"),
            "{error:?}"
        );
    }

    #[test]
    fn auth_fails_closed() {
        let (auth, _) = provisioned();
        let mut broker = FakeBroker::new(auth);
        let wrong = Credential {
            device_id: "device-1".to_owned(),
            token: "wrong".to_owned(),
        };
        assert_eq!(broker.connect(&wrong).unwrap_err(), BrokerError::AuthDenied);
        let unknown = Credential {
            device_id: "nope".to_owned(),
            token: "token-1".to_owned(),
        };
        assert_eq!(
            broker.connect(&unknown).unwrap_err(),
            BrokerError::AuthDenied
        );
        // Nothing was delivered: no retained manifest, no received wants.
        assert!(broker.retained_manifest("worlds/abc").is_none());
        assert_eq!(broker.received_wants, [] as [String; 0]);
        // And an unauthenticated device cannot publish.
        let manifest = example_manifest();
        assert_eq!(
            broker
                .publish_manifest("device-1", "worlds/abc", &manifest)
                .unwrap_err(),
            BrokerError::NotConnected
        );
    }

    #[test]
    fn tick_enforces_the_minimum_interval() {
        let mut device = FakeDevice::new("device-1", "worlds/abc", example_manifest());
        device.tick(1_000).unwrap();
        assert!(device.tick(1_000 + MIN_TIME_TICK_MS - 1).is_err());
        device.tick(1_000 + MIN_TIME_TICK_MS).unwrap();
        assert_eq!(device.journal.len(), 2);
    }

    proptest! {
        // Oracle: I-5 in #5783 requires a bounded store-and-forward journal.
        // The configured capacity is the FakeDevice model bound for this slice,
        // not an ESP32 firmware byte budget or battery-life claim.
        #[test]
        fn fake_device_journal_never_exceeds_default_capacity(tick_count in 0usize..=128) {
            let mut device = FakeDevice::new("device-1", "worlds/abc", example_manifest());
            for tick in 0..tick_count {
                device.tick((tick as u64 + 1) * MIN_TIME_TICK_MS).unwrap();
            }
            prop_assert!(
                device.journal.len() <= FAKE_DEVICE_JOURNAL_CAPACITY,
                "{} ticks retained {} entries over capacity {}",
                tick_count,
                device.journal.len(),
                FAKE_DEVICE_JOURNAL_CAPACITY,
            );
        }

        // Oracle: a drop-oldest reference model. After reconnect, retained
        // sequences are the newest capacity-sized suffix and missing ones
        // are represented by one contiguous gap range.
        #[test]
        fn fake_device_reports_exact_gap_after_reconnect(capacity in 1usize..=32, tick_count in 0usize..=128) {
            let mut device = FakeDevice::with_journal_capacity(
                "device-1", "worlds/abc", example_manifest(), capacity,
            ).unwrap();
            for tick in 0..tick_count {
                device.tick((tick as u64 + 1) * MIN_TIME_TICK_MS).unwrap();
            }
            let (auth, cred) = provisioned();
            let mut broker = FakeBroker::new(auth);
            device.connect(&mut broker, &cred).unwrap();

            let total = tick_count + 1; // connection itself is journaled
            let dropped = total.saturating_sub(capacity);
            let first_retained = dropped as u64 + 1;
            let expected_sequences: Vec<u64> = (first_retained..=total as u64).collect();
            let retained_sequences: Vec<u64> = device.journal_sequences.iter().copied().collect();
            prop_assert_eq!(retained_sequences, expected_sequences);
            prop_assert_eq!(device.journal.len(), total.min(capacity));
            if dropped == 0 {
                prop_assert_eq!(device.last_reconnect_gap, None);
            } else {
                prop_assert_eq!(
                    device.last_reconnect_gap,
                    Some(JournalGapSignal {
                        first_missing_sequence: 1,
                        last_missing_sequence: dropped as u64,
                    }),
                );
            }
        }
    }

    #[test]
    fn backoff_grows_and_caps() {
        assert_eq!(backoff_delay_ms(0), RECONNECT_BASE_MS);
        assert_eq!(backoff_delay_ms(1), RECONNECT_BASE_MS * 2);
        assert_eq!(backoff_delay_ms(100), RECONNECT_CAP_MS);
        let mut previous = 0;
        for attempt in 0..10 {
            let delay = backoff_delay_ms(attempt);
            assert!(delay >= previous);
            previous = delay;
        }
    }

    #[test]
    fn encoder_reports_as_key_with_signed_delta() {
        let device = FakeDevice::new("device-1", "worlds/abc", example_manifest());
        let event = device.encoder_event("volume", -3);
        assert_eq!(event["kind"], "Key");
        assert_eq!(event["args"]["delta"], -3);
    }

    #[test]
    fn journal_gap_signal_missing_count_handles_bounds() {
        let single = JournalGapSignal {
            first_missing_sequence: 5,
            last_missing_sequence: 5,
        };
        assert_eq!(single.missing_count(), 1);

        let range = JournalGapSignal {
            first_missing_sequence: 10,
            last_missing_sequence: 14,
        };
        assert_eq!(range.missing_count(), 5);

        let inverted = JournalGapSignal {
            first_missing_sequence: 9,
            last_missing_sequence: 4,
        };
        assert_eq!(inverted.missing_count(), 0);

        let full = JournalGapSignal {
            first_missing_sequence: 0,
            last_missing_sequence: u64::MAX,
        };
        assert_eq!(full.missing_count(), u64::MAX);
    }

    #[test]
    fn authenticator_revoke_and_counts() {
        let mut auth = Authenticator::new();
        assert!(auth.is_empty());
        assert_eq!(auth.len(), 0);
        assert!(!auth.revoke("device-1"));

        auth.provision("device-1", "secret-1");
        assert!(!auth.is_empty());
        assert_eq!(auth.len(), 1);

        let cred = Credential {
            device_id: "device-1".to_owned(),
            token: "secret-1".to_owned(),
        };
        assert!(auth.authenticate(&cred).is_ok());
        assert!(auth.revoke("device-1"));
        assert!(auth.is_empty());
        assert!(auth.authenticate(&cred).is_err());
    }

    #[test]
    fn broker_and_device_observability_accessors() {
        let mut auth = Authenticator::new();
        auth.provision("device-1", "secret-1");
        let mut broker = FakeBroker::new(auth);
        assert_eq!(broker.connected_count(), 0);
        assert!(!broker.is_connected("device-1"));

        let mut device =
            FakeDevice::with_journal_capacity("device-1", "worlds/abc", example_manifest(), 8)
                .unwrap();
        assert!(!device.is_connected());
        assert_eq!(device.failed_attempts(), 0);
        assert_eq!(device.journal_len(), 0);
        assert_eq!(device.journal_capacity(), 8);

        let bad_cred = Credential {
            device_id: "device-1".to_owned(),
            token: "wrong".to_owned(),
        };
        assert!(device.connect(&mut broker, &bad_cred).is_err());
        assert!(!device.is_connected());
        assert_eq!(device.failed_attempts(), 1);
        assert_eq!(broker.connected_count(), 0);

        let good_cred = Credential {
            device_id: "device-1".to_owned(),
            token: "secret-1".to_owned(),
        };
        assert!(device.connect(&mut broker, &good_cred).is_ok());
        assert!(device.is_connected());
        assert_eq!(device.failed_attempts(), 0);
        assert_eq!(broker.connected_count(), 1);
        assert!(broker.is_connected("device-1"));
    }
}
