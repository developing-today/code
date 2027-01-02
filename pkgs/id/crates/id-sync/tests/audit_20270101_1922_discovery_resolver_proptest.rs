//! Property-based tests for `id_sync::discovery_resolver` layer ordering and arbitration errors.

use id_sync::discovery_resolver::{Layer, Offer, arbitrate};
use proptest::prelude::*;

fn layer_strategy() -> impl Strategy<Value = Layer> {
    prop_oneof![
        Just(Layer::Invite),
        Just(Layer::Pkarr),
        any::<[u8; 32]>().prop_map(Layer::Registry),
    ]
}

fn non_announcement_offer_strategy() -> impl Strategy<Value = Offer> {
    prop_oneof![
        Just(Offer::Absent),
        "[a-zA-Z0-9 _-]{1,24}".prop_map(Offer::Delisted),
        "[a-zA-Z0-9 _-]{1,24}".prop_map(Offer::Failed),
    ]
}

#[test]
fn arbitrate_with_no_offers_reports_no_layer_asked() {
    let err = arbitrate(&[0_u8; 32], Vec::new(), 1_000);
    assert!(err.is_err());
    if let Err(e) = err {
        assert_eq!(e.to_string(), "no discovery layer was asked");
    }
}

proptest! {
    #[test]
    fn layer_ordering_places_invite_before_pkarr_before_registries(key in any::<[u8; 32]>()) {
        let reg = Layer::Registry(key);
        prop_assert!(Layer::Invite < Layer::Pkarr);
        prop_assert!(Layer::Pkarr < reg);
        prop_assert!(Layer::Invite < reg);

        prop_assert_eq!(Layer::Invite.to_string(), "invite link");
        prop_assert_eq!(Layer::Pkarr.to_string(), "pkarr");
        let reg_label = reg.to_string();
        prop_assert!(reg_label.starts_with("registry "));
        prop_assert_eq!(reg_label.len(), "registry ".len() + 8);
    }

    #[test]
    fn arbitrate_without_valid_announcement_names_every_layer(
        world_id in any::<[u8; 32]>(),
        offers in prop::collection::vec((layer_strategy(), non_announcement_offer_strategy()), 1..6),
        now in any::<u64>(),
    ) {
        let expected_labels: Vec<String> = offers.iter().map(|(layer, _)| layer.to_string()).collect();
        let res = arbitrate(&world_id, offers, now);
        prop_assert!(res.is_err());
        if let Err(err) = res {
            let rendered = err.to_string();
            prop_assert!(rendered.starts_with("no discovery layer served a valid announcement:"));
            for label in expected_labels {
                prop_assert!(rendered.contains(&label));
            }
        }
    }
}
