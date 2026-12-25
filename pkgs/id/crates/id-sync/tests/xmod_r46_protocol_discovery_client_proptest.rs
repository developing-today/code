//! Cross-module property-based tests for `protocol` and `discovery_client`
//! (Run 46, `20261224-041702`, Refs #4406).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_sync::announcement::Visibility;
use id_sync::discovery_client::{
    ClientDiscoveryConfig, RELAY_REQUIRED_DISCLOSURE, direct_connections_allowed,
    pkarr_publishable, registry_listable,
};
use id_sync::protocol::{META_ALPN, META_PROTOCOL_DOMAIN, MetaRequest, MetaResponse};
use iroh_blobs::Hash;
use proptest::prelude::*;

proptest! {
    #[test]
    fn meta_request_and_response_postcard_roundtrip_and_constants(
        filename in "[a-z][a-z0-9_./-]{0,24}",
        other_name in "[a-z][a-z0-9_./-]{0,24}",
        query in "[a-z0-9]{1,16}",
        prefer_name in any::<bool>(),
        success in any::<bool>(),
        hash_bytes in prop::array::uniform32(any::<u8>()),
        has_hash in any::<bool>(),
    ) {
        prop_assert_eq!(META_ALPN, b"/iroh-meta/3");
        prop_assert_eq!(META_PROTOCOL_DOMAIN, "id/sync/meta");

        let hash = Hash::from(hash_bytes);

        let reqs = vec![
            MetaRequest::Put {
                filename: filename.clone(),
                hash,
            },
            MetaRequest::Get {
                filename: filename.clone(),
            },
            MetaRequest::List,
            MetaRequest::Delete {
                filename: filename.clone(),
            },
            MetaRequest::Rename {
                from: filename.clone(),
                to: other_name.clone(),
            },
            MetaRequest::Copy {
                from: filename,
                to: other_name,
            },
            MetaRequest::Find { query, prefer_name },
        ];

        for req in &reqs {
            let wire = postcard::to_allocvec(req).unwrap();
            let decoded: MetaRequest = postcard::from_bytes(&wire).unwrap();
            prop_assert_eq!(format!("{decoded:?}"), format!("{req:?}"));
        }

        let resps = vec![
            MetaResponse::Put { success },
            MetaResponse::Get {
                hash: has_hash.then_some(hash),
            },
            MetaResponse::Delete { success },
            MetaResponse::Rename { success },
            MetaResponse::Copy { success },
        ];

        for resp in &resps {
            let wire = postcard::to_allocvec(resp).unwrap();
            let decoded: MetaResponse = postcard::from_bytes(&wire).unwrap();
            prop_assert_eq!(format!("{decoded:?}"), format!("{resp:?}"));
        }
    }

    #[test]
    fn client_discovery_config_subscribe_unsubscribe_idempotence(
        k1 in prop::array::uniform32(any::<u8>()),
        k2 in prop::array::uniform32(any::<u8>()),
        k3 in prop::array::uniform32(any::<u8>()),
    ) {
        prop_assume!(k1 != k2 && k2 != k3 && k1 != k3);

        let mut self_host = ClientDiscoveryConfig::fresh_self_host();
        prop_assert!(self_host.subscribed_registries.is_empty());
        prop_assert!(!self_host.relay_required);
        prop_assert!(!self_host.facts_required);
        prop_assert!(!self_host.is_subscribed(&k1));

        self_host.subscribe(k1);
        self_host.subscribe(k1);
        prop_assert_eq!(self_host.subscribed_registries.len(), 1);
        prop_assert!(self_host.is_subscribed(&k1));

        let mut hosted = ClientDiscoveryConfig::hosted_with_curated(k1);
        prop_assert!(hosted.is_subscribed(&k1));
        hosted.subscribe(k2);
        prop_assert_eq!(hosted.subscribed_registries.len(), 2);

        // Unsubscribing an unknown key is a no-op.
        hosted.unsubscribe(&k3);
        prop_assert_eq!(hosted.subscribed_registries.len(), 2);

        // Unsubscribing k1 leaves only k2.
        hosted.unsubscribe(&k1);
        prop_assert!(!hosted.is_subscribed(&k1));
        prop_assert!(hosted.is_subscribed(&k2));
        prop_assert_eq!(hosted.subscribed_registries.len(), 1);
    }

    #[test]
    fn visibility_and_relay_policy_predicates_hold(
        relay_required in any::<bool>(),
    ) {
        prop_assert!(!RELAY_REQUIRED_DISCLOSURE.is_empty());
        prop_assert_eq!(direct_connections_allowed(relay_required), !relay_required);

        prop_assert!(!pkarr_publishable(None));
        prop_assert!(pkarr_publishable(Some(Visibility::Unlisted)));
        prop_assert!(pkarr_publishable(Some(Visibility::Listed)));

        prop_assert!(!registry_listable(None));
        prop_assert!(!registry_listable(Some(Visibility::Unlisted)));
        prop_assert!(registry_listable(Some(Visibility::Listed)));
    }
}
