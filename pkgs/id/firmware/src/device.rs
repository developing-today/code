//! The firmware device: a closed-subset speaker against the #7976
//! [`FakeBroker`], with the field posture of design #8001 §5 —
//! distrust everything, journal locally, surface loss exactly.
//!
//! The behaviour mirrors the `FakeDevice` conformance model in
//! `id::device_bridge` (bounded journal, exact reconnect gap, tick
//! floor, capped backoff) and adds the two firmware-side rules the
//! model does not carry: reconnect jitter seeded per device (§4), and
//! a closed-subset guard on outgoing wants (invariant I-1).

use std::collections::VecDeque;

use anyhow::{Context, Result, bail, ensure};

use id::device_bridge::{
    BrokerError, Credential, FakeBroker, JournalGapSignal, MIN_TIME_TICK_MS, PROTOCOL_VERSION,
    RECONNECT_BASE_MS, backoff_delay_ms,
};
use id_caps::world_caps::DeviceManifest;

/// Default capacity of the skeleton's local journal. A conformance
/// setting, not a flash/RAM sizing claim (see #18694).
pub const JOURNAL_CAPACITY: usize = 64;

/// The closed subset of capabilities the firmware may ever put on the
/// wire (design #8001 invariant I-1). Anything else is a bug, not an
/// extension.
pub const CLOSED_SUBSET: [&str; 6] = [
    "device.info",
    "screen.show",
    "screen.text",
    "form.ask",
    "form.answer",
    "loc.position",
];

/// Whether `cap` is inside the closed subset.
#[must_use]
pub fn is_closed_subset(cap: &str) -> bool {
    CLOSED_SUBSET.contains(&cap)
}

/// Deterministic per-device jitter for reconnect backoff (§4): the
/// seed is a stable hash of the device identity, so one device always
/// computes the same schedule while a fleet does not synchronize.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct JitteredBackoff {
    seed: u64,
}

impl JitteredBackoff {
    /// Seed from the device id (FNV-1a; stability matters, not
    /// cryptographic strength — this is scheduling, not security).
    #[must_use]
    pub fn from_device_id(device_id: &str) -> Self {
        let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
        for byte in device_id.as_bytes() {
            hash ^= u64::from(*byte);
            hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
        }
        Self { seed: hash }
    }

    /// Delay before reconnect attempt `attempt` (0-based count of
    /// consecutive failures): the shared capped exponential backoff
    /// plus a deterministic jitter in `[0, RECONNECT_BASE_MS)`.
    #[must_use]
    pub fn delay_ms(&self, attempt: u32) -> u64 {
        let base = backoff_delay_ms(attempt);
        let jitter = (self.seed ^ u64::from(attempt).wrapping_mul(0x9e37_79b9_7f4a_7c15))
            % RECONNECT_BASE_MS;
        base.saturating_add(jitter)
    }
}

/// The firmware skeleton device.
#[derive(Debug)]
pub struct FirmwareDevice {
    /// Device id; also the credential identity.
    pub device_id: String,
    /// World prefix this device publishes under.
    pub prefix: String,
    manifest: DeviceManifest,
    credential: Credential,
    /// Bounded local journal, oldest first.
    pub journal: VecDeque<String>,
    /// Sequence numbers parallel to `journal`.
    pub journal_sequences: VecDeque<u64>,
    journal_capacity: usize,
    next_sequence: u64,
    pending_gap: Option<JournalGapSignal>,
    /// Gap surfaced by the most recent successful reconnect.
    pub last_reconnect_gap: Option<JournalGapSignal>,
    last_tick_ms: Option<u64>,
    failed_attempts: u32,
    backoff: JitteredBackoff,
    connected: bool,
    /// Single-room `WireProfile::Thin` postcard client (`S3.16`).
    pub thin: crate::thin_profile::ThinClient,
}

impl FirmwareDevice {
    /// Build a device with the default journal capacity.
    #[must_use]
    pub fn new(
        device_id: &str,
        prefix: &str,
        manifest: DeviceManifest,
        credential: Credential,
    ) -> Self {
        Self::build(device_id, prefix, manifest, credential, JOURNAL_CAPACITY)
    }

    fn build(
        device_id: &str,
        prefix: &str,
        manifest: DeviceManifest,
        credential: Credential,
        capacity: usize,
    ) -> Self {
        Self {
            device_id: device_id.to_owned(),
            prefix: prefix.to_owned(),
            manifest,
            credential,
            journal: VecDeque::with_capacity(capacity),
            journal_sequences: VecDeque::with_capacity(capacity),
            journal_capacity: capacity,
            next_sequence: 1,
            pending_gap: None,
            last_reconnect_gap: None,
            last_tick_ms: None,
            failed_attempts: 0,
            backoff: JitteredBackoff::from_device_id(device_id),
            connected: false,
            thin: crate::thin_profile::ThinClient::new(),
        }
    }

    /// Build a device with an explicit journal capacity so conformance
    /// tests can force overflow cheaply.
    ///
    /// # Errors
    ///
    /// Fails when `capacity` is zero.
    pub fn with_journal_capacity(
        device_id: &str,
        prefix: &str,
        manifest: DeviceManifest,
        credential: Credential,
        capacity: usize,
    ) -> Result<Self> {
        ensure!(capacity > 0, "journal capacity must be non-zero");
        Ok(Self::build(
            device_id, prefix, manifest, credential, capacity,
        ))
    }

    fn record(&mut self, event: String) -> Result<()> {
        let sequence = self.next_sequence;
        let next = sequence
            .checked_add(1)
            .context("journal sequence exhausted")?;
        if self.journal.len() == self.journal_capacity {
            let _dropped = self.journal.pop_front().context("journal queue diverged")?;
            let dropped_sequence = self
                .journal_sequences
                .pop_front()
                .context("journal sequence queue diverged")?;
            match self.pending_gap.as_mut() {
                Some(gap) if gap.last_missing_sequence.checked_add(1) == Some(dropped_sequence) => {
                    gap.last_missing_sequence = dropped_sequence;
                }
                _ => {
                    self.pending_gap = Some(JournalGapSignal {
                        first_missing_sequence: dropped_sequence,
                        last_missing_sequence: dropped_sequence,
                    });
                }
            }
        }
        self.journal.push_back(event);
        self.journal_sequences.push_back(sequence);
        self.next_sequence = next;
        Ok(())
    }

    /// Connect and publish the retained manifest. Fails closed: a
    /// refused credential publishes nothing and delivers nothing.
    ///
    /// # Errors
    ///
    /// Propagates broker failures; failed attempts drive the backoff.
    pub fn connect(&mut self, broker: &mut FakeBroker) -> std::result::Result<(), BrokerError> {
        self.last_reconnect_gap = None;
        match broker.connect(&self.credential) {
            Ok(()) => {
                self.connected = true;
                self.failed_attempts = 0;
                broker.publish_manifest(&self.device_id, &self.prefix, &self.manifest)?;
                self.record("connected".to_owned())
                    .map_err(|_| BrokerError::JournalSequenceExhausted)?;
                self.last_reconnect_gap = self.pending_gap.take();
                Ok(())
            }
            Err(error) => {
                self.failed_attempts = self.failed_attempts.saturating_add(1);
                Err(error)
            }
        }
    }

    /// Whether the device currently holds a broker connection.
    #[must_use]
    pub fn is_connected(&self) -> bool {
        self.connected
    }

    /// Delay before the next reconnect attempt, jittered per device.
    #[must_use]
    pub fn reconnect_delay_ms(&self) -> u64 {
        self.backoff.delay_ms(self.failed_attempts)
    }

    /// Record one tick, no faster than the 1 Hz floor.
    ///
    /// # Errors
    ///
    /// Fails when `now_ms` is sooner than the minimum interval after
    /// the previous tick.
    pub fn tick(&mut self, now_ms: u64) -> Result<()> {
        if let Some(last) = self.last_tick_ms {
            ensure!(
                now_ms.saturating_sub(last) >= MIN_TIME_TICK_MS,
                "tick sooner than minimum {MIN_TIME_TICK_MS}ms interval"
            );
        }
        self.record(format!("tick:{now_ms}"))?;
        self.last_tick_ms = Some(now_ms);
        Ok(())
    }

    /// Build and publish a wants document for `requests`
    /// (`(id, cap, args)` triples). Every capability must sit inside
    /// the closed subset (I-1); the document is never retained.
    ///
    /// # Errors
    ///
    /// Fails on an out-of-subset capability before anything is
    /// published, and propagates broker failures.
    pub fn publish_wants(
        &self,
        broker: &mut FakeBroker,
        requests: &[(&str, &str, serde_json::Value)],
    ) -> Result<()> {
        for (_, cap, _) in requests {
            if !is_closed_subset(cap) {
                bail!("capability {cap} is outside the closed subset");
            }
        }
        let body = serde_json::json!({
            "v": 1,
            "requests": requests
                .iter()
                .map(|(id, cap, args)| serde_json::json!({"id": id, "cap": cap, "args": args}))
                .collect::<Vec<_>>(),
        })
        .to_string();
        broker
            .publish_wants(&self.device_id, &body, false)
            .map_err(anyhow::Error::from)
    }

    /// Report a rotary-encoder step as a `Key` event with a signed
    /// delta, the same shape the bridge model uses.
    #[must_use]
    pub fn encoder_event(&self, key: &str, delta: i32) -> serde_json::Value {
        serde_json::json!({
            "protocol": PROTOCOL_VERSION,
            "kind": "Key",
            "key": key,
            "args": {"delta": delta},
        })
    }

    /// Build a `WireProfile::Thin` `JournalHead` tick frame honoring [`crate::target::TICK_FLOOR_MS`].
    pub fn thin_tick_frame(
        &mut self,
        sender: [u8; 32],
        now_ms: u64,
    ) -> std::result::Result<Vec<u8>, crate::thin_profile::ThinError> {
        self.thin.build_tick_frame(sender, now_ms)
    }

    /// Apply an inbound `WireProfile::Thin` frame to the device's single-room client.
    pub fn apply_thin_frame(
        &mut self,
        bytes: &[u8],
    ) -> std::result::Result<crate::thin_profile::ThinFrame, crate::thin_profile::ThinError> {
        self.thin.apply_frame(bytes)
    }
}
