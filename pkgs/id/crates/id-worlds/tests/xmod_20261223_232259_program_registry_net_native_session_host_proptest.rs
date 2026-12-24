//! Property-based tests for `program_registry_net`, `world_native`, and
//! `session_host` (`Refs #20785`).

use id_sync::host::SessionHost;
use id_worlds::program_registry_net::{
    MAX_LIST_RECORDS, REGISTRY_ALPN, RegistryNetError, RegistryRequest, RegistryResponse,
};
use id_worlds::world_hub::WorldHub;
use id_worlds::world_native::{NativeLimits, is_native_module};
use proptest::prelude::*;

fn assert_world_hub_implements_session_host<T: SessionHost>() {}

proptest! {
    #[test]
    fn registry_request_serde_roundtrips_and_rejects_unknown_fields(
        author in proptest::option::of("[0-9a-f]{4,32}"),
        name in proptest::option::of("[a-z][a-z0-9_-]{1,16}"),
        hash in "[0-9a-f]{8,64}",
        sig in "[0-9a-f]{8,64}",
        length in 0_u64..10_000_000_u64,
    ) {
        prop_assert_eq!(REGISTRY_ALPN, b"/id-program-registry/1");
        prop_assert_eq!(MAX_LIST_RECORDS, 100_000);

        let reqs = [
            RegistryRequest::List { author, name },
            RegistryRequest::Fetch { content_hash: hash.clone() },
            RegistryRequest::Publish { length },
            RegistryRequest::Unpublish {
                content_hash: hash.clone(),
                signature: sig,
            },
        ];
        for req in reqs {
            let json = serde_json::to_string(&req)
                .map_err(|e| TestCaseError::fail(format!("serialize req failed: {e}")))?;
            let back: RegistryRequest = serde_json::from_str(&json)
                .map_err(|e| TestCaseError::fail(format!("deserialize req failed: {e}")))?;
            prop_assert_eq!(back, req);
        }

        let extra = format!(
            r#"{{"op":"fetch","content_hash":"{hash}","unexpected":true}}"#
        );
        prop_assert!(serde_json::from_str::<RegistryRequest>(&extra).is_err());
    }

    #[test]
    fn registry_response_serde_roundtrips_and_error_display(
        count in 0_usize..100_000_usize,
        length in 0_u64..10_000_000_u64,
        code in "[a-z_]{2,20}",
        message in "[A-Za-z0-9 ._-]{1,40}",
    ) {
        let resps = [
            RegistryResponse::Records { count },
            RegistryResponse::Bundle { length },
            RegistryResponse::Error {
                code,
                message: message.clone(),
            },
        ];
        for resp in resps {
            let json = serde_json::to_string(&resp)
                .map_err(|e| TestCaseError::fail(format!("serialize resp failed: {e}")))?;
            let back: RegistryResponse = serde_json::from_str(&json)
                .map_err(|e| TestCaseError::fail(format!("deserialize resp failed: {e}")))?;
            prop_assert_eq!(back, resp);
        }

        let err = RegistryNetError::Invalid(message.clone());
        prop_assert!(err.to_string().contains(&message));
    }

    #[test]
    fn world_native_is_native_module_detects_elf_magic_only(
        tail in proptest::collection::vec(any::<u8>(), 0..64),
    ) {
        let mut elf = b"\x7fELF".to_vec();
        elf.extend_from_slice(&tail);
        prop_assert!(is_native_module(&elf));

        let mut wasm = b"\x00asm".to_vec();
        wasm.extend_from_slice(&tail);
        prop_assert!(!is_native_module(&wasm));
    }

    #[test]
    fn world_native_rejects_short_and_non_elf_prefixes(
        short in proptest::collection::vec(any::<u8>(), 0..4),
        first_byte in any::<u8>().prop_filter("not 0x7f", |b| *b != 0x7f),
        rest in proptest::collection::vec(any::<u8>(), 3..32),
    ) {
        prop_assert!(!is_native_module(&short));
        let mut non_elf = vec![first_byte];
        non_elf.extend_from_slice(&rest);
        prop_assert!(!is_native_module(&non_elf));
    }

    #[test]
    fn world_native_limits_default_and_session_host_trait_seam(
        _seed in any::<u8>(),
    ) {
        let limits = NativeLimits::default();
        let dbg = format!("{limits:?}");
        prop_assert!(!dbg.is_empty());
        assert_world_hub_implements_session_host::<WorldHub>();
    }
}
