#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use id_currency_registry::factory::{
    ACCOUNT_DOMAIN_SEP, AccountCluster, AccountSpec, ClusterError, CreateOutcome, Factory,
    PLATFORM_OWNER_ID, account_spec, derive_account_id, transfer_code,
};
use id_currency_registry::registry::AccountKind;

struct MockCluster {
    created: BTreeSet<u128>,
}

impl AccountCluster for MockCluster {
    fn create_account(&mut self, spec: &AccountSpec) -> Result<CreateOutcome, ClusterError> {
        if self.created.insert(spec.id) {
            Ok(CreateOutcome::Created)
        } else {
            Ok(CreateOutcome::Exists)
        }
    }
}

#[test]
fn derive_account_id_and_factory_ensure_account_are_deterministic() {
    assert_eq!(ACCOUNT_DOMAIN_SEP, "id-currency/account/v1");
    assert_eq!(PLATFORM_OWNER_ID, "platform");

    let a1 = derive_account_id(1_048_576, AccountKind::Holder, "alice", "");
    let a2 = derive_account_id(1_048_576, AccountKind::Holder, "alice", "");
    let b1 = derive_account_id(1_048_576, AccountKind::Holder, "bob", "");
    assert_eq!(a1, a2);
    assert_ne!(a1, b1);

    let spec = account_spec(1_048_576, AccountKind::Issuer, "issuer-1", "");
    assert_eq!(
        spec.id,
        derive_account_id(1_048_576, AccountKind::Issuer, "issuer-1", "")
    );
    assert_eq!(spec.kind, AccountKind::Issuer);

    let mut cluster = MockCluster {
        created: BTreeSet::new(),
    };
    let id1 =
        Factory::ensure_account(&mut cluster, 1_048_576, "alice", AccountKind::Holder, "").unwrap();
    let id2 =
        Factory::ensure_account(&mut cluster, 1_048_576, "alice", AccountKind::Holder, "").unwrap();
    assert_eq!(id1, id2);
    assert_eq!(cluster.created.len(), 1);
}

#[test]
fn transfer_code_classify_maps_all_reserved_ranges() {
    use transfer_code::{
        CONVERSION_LEG_START, CORRECTION_START, FEE_START, HOLDER_TRANSFER_START, ISSUANCE_START,
        PENDING_HOLD_REDEMPTION_START, TransferClass, classify,
    };
    assert_eq!(classify(0), TransferClass::Unreserved);
    assert_eq!(classify(ISSUANCE_START), TransferClass::Issuance);
    assert_eq!(
        classify(HOLDER_TRANSFER_START),
        TransferClass::HolderTransfer
    );
    assert_eq!(classify(CONVERSION_LEG_START), TransferClass::ConversionLeg);
    assert_eq!(classify(FEE_START), TransferClass::Fee);
    assert_eq!(classify(CORRECTION_START), TransferClass::Correction);
    assert_eq!(
        classify(PENDING_HOLD_REDEMPTION_START),
        TransferClass::PendingHoldRedemption
    );
}
