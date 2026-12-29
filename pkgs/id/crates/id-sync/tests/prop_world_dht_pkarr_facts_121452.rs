//! Property-based tests spanning `world_facts_pkarr` (default features)
//! and `world_dht` (gated behind `#[cfg(feature = "dht")]`) (`id-sync`, Wave 2).

use id_sync::announcement_pkarr::{txt_packet, txt_packet_multi};
use id_sync::world_facts_pkarr::{FACTS_RECORD_LABEL, facts_records, resolve_facts};
use proptest::prelude::*;

#[path = "support/property.rs"]
mod property;
use property::failed;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn world_facts_pkarr_txt_packet_roundtrip_and_label_isolation(
        world_key in any::<[u8; 32]>(),
        facts_body in prop::collection::vec(any::<u8>(), 1..180),
        other_body in prop::collection::vec(any::<u8>(), 1..120),
        short_payload in prop::collection::vec(any::<u8>(), 0..72),
    ) {
        let single_dns = txt_packet(&world_key, FACTS_RECORD_LABEL, &[facts_body.as_slice()])
            .map_err(failed("facts txt packet encodes"))?;
        let extracted = facts_records(&single_dns, &world_key).map_err(failed("facts records decode"))?;
        prop_assert_eq!(extracted, vec![facts_body.clone()]);

        let multi_dns = txt_packet_multi(
            &world_key,
            &[("_ida", other_body.as_slice()), (FACTS_RECORD_LABEL, facts_body.as_slice())],
        )
        .map_err(failed("multi-label txt packet encodes"))?;
        let isolated = facts_records(&multi_dns, &world_key).map_err(failed("isolated facts decode"))?;
        prop_assert_eq!(isolated, vec![facts_body]);

        // Relay payloads require 64-byte signature + 8-byte timestamp + valid DNS packet;
        // truncated or unsigned bytes must always fail closed.
        prop_assert!(resolve_facts(&world_key, &short_payload).is_err());
    }
}

#[cfg(feature = "dht")]
mod dht_props {
    use std::collections::BTreeSet;
    use std::sync::Mutex;

    use id_sync::dht::DhtPolicy;
    use id_sync::world_dht::{AnnounceSink, RegisterRefusal, WorldAnnouncer, world_infohash};
    use n0_mainline::Id;
    use proptest::prelude::*;

    #[derive(Default, Debug)]
    struct MemorySink {
        ids: Mutex<BTreeSet<Id>>,
    }

    impl AnnounceSink for MemorySink {
        fn add_infohash(&self, infohash: Id) -> bool {
            self.ids
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .insert(infohash)
        }

        fn remove_infohash(&self, infohash: &Id) -> bool {
            self.ids
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .remove(infohash)
        }

        fn infohashes(&self) -> Vec<Id> {
            self.ids
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .iter()
                .copied()
                .collect()
        }
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(32))]

        #[test]
        fn world_dht_infohash_determinism_and_private_world_refusal(
            w1 in "[a-z0-9-]{1,20}",
            w2 in "[a-z0-9-]{1,20}",
            w3 in "[a-z0-9-]{1,20}",
        ) {
            prop_assume!(w1 != w2 && w2 != w3 && w1 != w3);
            prop_assert_eq!(world_infohash(&w1), world_infohash(&w1));
            prop_assert_ne!(world_infohash(&w1), world_infohash(&w2));

            let mut announcer = WorldAnnouncer::with_sink(MemorySink::default());
            prop_assert_eq!(
                announcer.register(&w1, false),
                Err(RegisterRefusal::PrivateWorld(w1.clone()))
            );
            prop_assert_eq!(announcer.register(&w2, true), Ok(true));
            prop_assert_eq!(announcer.register(&w2, true), Ok(false));

            let served: BTreeSet<String> = [w1.clone(), w2.clone(), w3.clone()].into_iter().collect();
            let report = announcer.sync(&DhtPolicy::Server, &served, |w| w != w1);
            prop_assert!(report.added.contains(&w3));
            prop_assert_eq!(report.refused, vec![(w1.clone(), RegisterRefusal::PrivateWorld(w1))]);

            let announced: BTreeSet<String> = announcer
                .announced_worlds()
                .map(str::to_owned)
                .collect();
            let expected: BTreeSet<String> = [w2, w3].into_iter().collect();
            prop_assert_eq!(announced, expected);
        }
    }
}
