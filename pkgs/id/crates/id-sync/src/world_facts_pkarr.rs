//! Pre-join world facts carried in the announcement's pkarr packet
//! (#18843 step 3b).
//!
//! The transport ruling is recorded on #18843 (lane 1811-B-JK,
//! 2026-12-03): the signed [`SignedWorldFacts`] record travels as a
//! sibling `TXT` record under the world key, in the same DNS packet
//! as the announcement — not in the announcement (field-capped by
//! design), not in a registry list (registries hold discovery
//! opinions, never world custody data), and not on a host endpoint
//! (facts must not depend on the host being online). One pkarr item
//! exists per key, so the facts ride the announcement's packet:
//! [`Publisher::publish_with_facts`](crate::announcement_pkarr::Publisher::publish_with_facts)
//! builds it, and [`resolve_with_facts`] reads a fetched payload
//! back into the announcement plus its facts record.
//!
//! The record body is [`SignedWorldFacts::to_bytes`]: the operator
//! signature followed by the facts' canonical bytes. The client rule
//! is the one the ruling names: a fetched record counts only when
//! the packet verifies under the world key, the record's own
//! signature verifies against its stated operator, and its digest
//! equals the announcement's bound `facts_hash` — the last check is
//! [`crate::discovery_join::facts_state`], which renders the outcome
//! as verified / mismatched / absent for the join plan.

use anyhow::{Result, anyhow, ensure};

use id_caps::world_facts::SignedWorldFacts;

use crate::announcement::SignedAnnouncement;
use crate::announcement_pkarr::{self, PkarrItem};

/// The record label the facts record lives under, beside the
/// announcement's `_ida`.
pub const FACTS_RECORD_LABEL: &str = "_idf";

/// Every facts record in `dns`, as its joined character-strings.
/// A record counts when it is `TXT`/`IN` and named `_idf` or
/// `_idf.<z32 world key>`; other records are ignored.
///
/// # Errors
///
/// Fails when the packet is malformed.
pub fn facts_records(dns: &[u8], world_key: &[u8; 32]) -> Result<Vec<Vec<u8>>> {
    announcement_pkarr::txt_records(dns, world_key, FACTS_RECORD_LABEL)
}

/// The resolver's facts step on one relay payload fetched for
/// `world_key`: verify the pkarr signature, then read the facts
/// record. No facts record is `Ok(None)` — a world that publishes
/// none is the ordinary absent case of the join plan, not an error.
///
/// # Errors
///
/// Fails on a bad pkarr signature, more than one facts record, a
/// record body that does not decode, or a record whose operator
/// signature does not verify.
pub fn resolve_facts(world_key: &[u8; 32], payload: &[u8]) -> Result<Option<SignedWorldFacts>> {
    let item = PkarrItem::from_relay_payload(payload)?;
    item.verify(world_key)?;
    let mut records = facts_records(&item.dns_packet, world_key)?;
    ensure!(
        records.len() <= 1,
        "packet carries {} facts records, not at most one",
        records.len()
    );
    let Some(body) = records.pop() else {
        return Ok(None);
    };
    let record = SignedWorldFacts::from_bytes(&body).map_err(|refusal| {
        anyhow!("facts record does not decode: {}", refusal.code())
    })?;
    record
        .verify_signature()
        .map_err(|refusal| anyhow!("facts record does not verify: {}", refusal.code()))?;
    Ok(Some(record))
}

/// Resolve one relay payload into the announcement and the facts
/// record that rode with it, valid at `now` (Unix seconds). The
/// announcement half runs the full
/// [`announcement_pkarr::resolve`] check order; the facts half runs
/// [`resolve_facts`] on the same payload, so the pair always comes
/// from one signed packet — never an announcement from one publish
/// and facts from another.
///
/// # Errors
///
/// Fails under every rule of [`announcement_pkarr::resolve`] and
/// [`resolve_facts`].
pub fn resolve_with_facts(
    world_key: &[u8; 32],
    payload: &[u8],
    now: u64,
) -> Result<(SignedAnnouncement, Option<SignedWorldFacts>)> {
    let signed = announcement_pkarr::resolve(world_key, payload, now)?;
    let facts = resolve_facts(world_key, payload)?;
    Ok((signed, facts))
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;
    use crate::announcement::{Announcement, Occupancy, Subject, Visibility};
    use crate::announcement_pkarr::{DEFAULT_LIFETIME_SECONDS, Publisher};
    use crate::discovery_join::{FactsState, facts_state};
    use ed25519_dalek::SigningKey;
    use id_caps::declaration::ProviderIdentity;
    use id_caps::world_facts::{
        FACTS_HASH_ALGORITHM, PersistencePolicy, WorldFacts, WORLD_FACTS_FORMAT_VERSION,
    };

    const ISSUED: u64 = 1_763_500_000;

    fn world_key() -> SigningKey {
        SigningKey::from_bytes(&[7; 32])
    }

    fn fields() -> Announcement {
        let key = world_key();
        let node = SigningKey::from_bytes(&[8; 32]);
        Announcement {
            world_id: key.verifying_key().to_bytes(),
            name: "harbor".to_owned(),
            description: "a quiet test world".to_owned(),
            subject: Subject::Endpoint {
                node_id: node.verifying_key().to_bytes(),
                relay: None,
            },
            occupancy: Occupancy::HasRoom,
            tags: vec!["calm".to_owned()],
            visibility: Visibility::Listed,
            issued_at: 0,
            expires_at: 1,
            seq: 0,
            facts_hash: None,
        }
    }

    fn facts_record() -> SignedWorldFacts {
        let operator = SigningKey::from_bytes(&[11; 32]);
        SignedWorldFacts::sign(
            WorldFacts {
                format_version: WORLD_FACTS_FORMAT_VERSION,
                hash_algorithm: FACTS_HASH_ALGORITHM.to_owned(),
                world: "harbor".to_owned(),
                operator: ProviderIdentity::from_verifying_key(&operator.verifying_key()),
                epoch: 1,
                ruleset: "harbor-rules".to_owned(),
                exercised_capabilities: vec!["chat.say".to_owned()],
                persistence_policy: PersistencePolicy::LocalDurable,
                platform_digest: "00".repeat(32),
                issued_at: ISSUED,
                expires_at: None,
            },
            &operator,
        )
    }

    #[test]
    fn facts_ride_the_announcement_packet_and_resolve_verified() {
        // Oracle: the step-3a facts state — a record fetched over
        // this transport must render Verified against the
        // announcement that carried it.
        let key = world_key();
        let world = key.verifying_key().to_bytes();
        let record = facts_record();
        let mut publisher = Publisher::new(key, DEFAULT_LIFETIME_SECONDS).unwrap();
        let item = publisher
            .publish_with_facts(&fields(), &record, ISSUED * 1_000_000)
            .unwrap();
        let (signed, facts) =
            resolve_with_facts(&world, &item.to_relay_payload(), ISSUED + 60).unwrap();
        assert_eq!(
            signed.announcement.facts_hash,
            Some(record.facts.digest_bytes())
        );
        let facts = facts.unwrap();
        assert_eq!(facts, record);
        assert!(matches!(
            facts_state(&signed.announcement, Some(&facts)),
            FactsState::Verified(_)
        ));
        // The plain announcement resolver still reads the packet:
        // exactly one announcement record, facts ignored.
        assert_eq!(
            announcement_pkarr::resolve(&world, &item.to_relay_payload(), ISSUED + 60).unwrap(),
            signed
        );
    }

    #[test]
    fn a_packet_without_facts_resolves_to_the_absent_state() {
        let key = world_key();
        let world = key.verifying_key().to_bytes();
        let mut publisher = Publisher::new(key, DEFAULT_LIFETIME_SECONDS).unwrap();
        let item = publisher.publish(&fields(), ISSUED * 1_000_000).unwrap();
        let (signed, facts) =
            resolve_with_facts(&world, &item.to_relay_payload(), ISSUED + 60).unwrap();
        assert_eq!(facts, None);
        assert!(matches!(
            facts_state(&signed.announcement, facts.as_ref()),
            FactsState::Absent
        ));
    }

    #[test]
    fn publication_refuses_a_record_the_announcement_does_not_bind() {
        let key = world_key();
        let mut publisher = Publisher::new(key, DEFAULT_LIFETIME_SECONDS).unwrap();
        let mut bound_elsewhere = fields();
        bound_elsewhere.facts_hash = Some([9; 32]);
        assert!(
            publisher
                .publish_with_facts(&bound_elsewhere, &facts_record(), ISSUED * 1_000_000)
                .is_err()
        );
        // A failed publication does not consume the sequence: the
        // same timestamp still publishes afterwards.
        let item = publisher
            .publish_with_facts(&fields(), &facts_record(), ISSUED * 1_000_000)
            .unwrap();
        assert_eq!(item.timestamp_us, ISSUED * 1_000_000);
    }

    #[test]
    fn a_forged_facts_signature_is_refused_at_resolve() {
        let key = world_key();
        let world = key.verifying_key().to_bytes();
        let mut publisher = Publisher::new(key.clone(), DEFAULT_LIFETIME_SECONDS).unwrap();
        let item = publisher
            .publish_with_facts(&fields(), &facts_record(), ISSUED * 1_000_000)
            .unwrap();
        // Rebuild the packet with a corrupted facts signature and
        // re-sign the packet under the world key (a relay-side or
        // transport tamper that keeps the packet itself valid): the
        // facts record's own signature is what refuses it.
        let mut forged = facts_record();
        forged.signature[0] ^= 1;
        let announcement_bytes =
            announcement_pkarr::resolve(&world, &item.to_relay_payload(), ISSUED + 60)
                .unwrap()
                .to_bytes()
                .unwrap();
        let packet = announcement_pkarr::txt_packet_multi(
            &world,
            &[
                (
                    announcement_pkarr::RECORD_LABEL,
                    announcement_bytes.as_slice(),
                ),
                (FACTS_RECORD_LABEL, forged.to_bytes().as_slice()),
            ],
        )
        .unwrap();
        let tampered =
            PkarrItem::sign_packet(&key, item.timestamp_us, packet).unwrap();
        assert!(resolve_facts(&world, &tampered.to_relay_payload()).is_err());
    }

    #[test]
    fn an_oversized_facts_record_breaks_the_packet_budget() {
        let key = world_key();
        let mut publisher = Publisher::new(key, DEFAULT_LIFETIME_SECONDS).unwrap();
        let operator = SigningKey::from_bytes(&[11; 32]);
        let mut big = facts_record().facts;
        big.exercised_capabilities = (0..200).map(|i| format!("capability-{i}")).collect();
        let big = SignedWorldFacts::sign(big, &operator);
        assert!(
            publisher
                .publish_with_facts(&fields(), &big, ISSUED * 1_000_000)
                .is_err()
        );
    }
}
