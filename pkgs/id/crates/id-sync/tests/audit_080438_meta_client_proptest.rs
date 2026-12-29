//! Property-based tests for `id_sync::meta_client` response error mapping,
//! wire preservation, and response cap constants.

use std::time::Duration;

use id_sync::meta_client::{
    MAX_RESPONSE_BYTES, META_RESPONSE_TIMEOUT, capped_response_error, expect_ok,
};
use id_sync::protocol::{MetaResponse, decode_meta_exact};
use iroh::endpoint::ReadToEndError;
use proptest::prelude::*;

#[derive(Clone, Debug)]
enum OkVariant {
    Put(bool),
    Delete(bool),
    Rename(bool),
    Copy(bool),
    SetTag(bool),
    DelTag { success: bool, deleted: u32 },
    MigrateTags(usize),
    Published(Option<String>),
    Unpublished(bool),
    FindWindowTotal(u64),
    EmptyList,
    EmptyFind,
    EmptyTags,
    EmptyPeers,
    EmptyPublications,
}

impl OkVariant {
    fn into_response(self) -> MetaResponse {
        match self {
            Self::Put(success) => MetaResponse::Put { success },
            Self::Delete(success) => MetaResponse::Delete { success },
            Self::Rename(success) => MetaResponse::Rename { success },
            Self::Copy(success) => MetaResponse::Copy { success },
            Self::SetTag(success) => MetaResponse::SetTag { success },
            Self::DelTag { success, deleted } => MetaResponse::DelTag { success, deleted },
            Self::MigrateTags(migrated) => MetaResponse::MigrateTags { migrated },
            Self::Published(warning) => MetaResponse::Published { warning },
            Self::Unpublished(success) => MetaResponse::Unpublished { success },
            Self::FindWindowTotal(total) => MetaResponse::FindWindow {
                total,
                matches: Vec::new(),
            },
            Self::EmptyList => MetaResponse::List { items: Vec::new() },
            Self::EmptyFind => MetaResponse::Find {
                matches: Vec::new(),
            },
            Self::EmptyTags => MetaResponse::GetTags { tags: Vec::new() },
            Self::EmptyPeers => MetaResponse::ListPeers { peers: Vec::new() },
            Self::EmptyPublications => MetaResponse::Publications { items: Vec::new() },
        }
    }
}

fn arb_ok_variant() -> impl Strategy<Value = OkVariant> {
    prop_oneof![
        any::<bool>().prop_map(OkVariant::Put),
        any::<bool>().prop_map(OkVariant::Delete),
        any::<bool>().prop_map(OkVariant::Rename),
        any::<bool>().prop_map(OkVariant::Copy),
        any::<bool>().prop_map(OkVariant::SetTag),
        (any::<bool>(), any::<u32>())
            .prop_map(|(success, deleted)| OkVariant::DelTag { success, deleted }),
        (0_usize..10_000_usize).prop_map(OkVariant::MigrateTags),
        proptest::option::of("[ -~]{0,64}").prop_map(OkVariant::Published),
        any::<bool>().prop_map(OkVariant::Unpublished),
        any::<u64>().prop_map(OkVariant::FindWindowTotal),
        Just(OkVariant::EmptyList),
        Just(OkVariant::EmptyFind),
        Just(OkVariant::EmptyTags),
        Just(OkVariant::EmptyPeers),
        Just(OkVariant::EmptyPublications),
    ]
}

#[test]
fn meta_client_constants_and_too_long_error_contract() {
    assert_eq!(MAX_RESPONSE_BYTES, 64 * 1024 * 1024);
    assert_eq!(META_RESPONSE_TIMEOUT, Duration::from_secs(45));

    let err = capped_response_error(ReadToEndError::TooLong);
    let rendered = err.to_string();
    assert!(rendered.contains(&MAX_RESPONSE_BYTES.to_string()));
    assert!(rendered.contains("response too large"));
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn expect_ok_turns_error_variant_into_err_preserving_exact_message(
        message in "[ -~]{0,160}",
    ) {
        let res = expect_ok(MetaResponse::Error {
            message: message.clone(),
        });
        prop_assert!(res.is_err());
        if let Err(err) = res {
            prop_assert_eq!(err.to_string(), message);
        }
    }

    #[test]
    fn expect_ok_preserves_non_error_variants_and_exact_wire_encoding(
        variant in arb_ok_variant(),
    ) {
        let original = variant.clone().into_response();
        let before = postcard::to_allocvec(&original);
        prop_assert!(before.is_ok());

        let passed = expect_ok(variant.into_response());
        prop_assert!(passed.is_ok());

        if let (Ok(before_bytes), Ok(resp)) = (before, passed) {
            let after_bytes = postcard::to_allocvec(&resp);
            prop_assert_eq!(after_bytes.ok(), Some(before_bytes.clone()));

            let decoded = decode_meta_exact::<MetaResponse>(&before_bytes);
            prop_assert!(decoded.is_ok());
            if let Ok(decoded_resp) = decoded {
                prop_assert_eq!(postcard::to_allocvec(&decoded_resp).ok(), Some(before_bytes));
            }
        }
    }
}
