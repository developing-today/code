//! Property-based tests for `host::migrate::MigrationOut` and
//! `world_session::hex` (`encode_hex`, `decode_hex`) invariants
//! (`id-worlds` audit wave 51, Refs #20785).

use std::path::PathBuf;

use id_worlds::host::MigrationOut;
use id_worlds::world_session::{MAX_FRAME_BYTES, decode_hex, encode_hex};
use proptest::prelude::*;

proptest! {
    #[test]
    fn session_hex_encode_decode_roundtrips_and_accepts_uppercase(
        bytes in prop::collection::vec(any::<u8>(), 0..=256),
    ) {
        let encoded = encode_hex(&bytes);
        prop_assert_eq!(encoded.len(), bytes.len().saturating_mul(2));
        prop_assert!(encoded.bytes().all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase()));

        prop_assert_eq!(decode_hex(&encoded), Some(bytes.clone()));
        prop_assert_eq!(decode_hex(&encoded.to_ascii_uppercase()), Some(bytes));
    }

    #[test]
    fn session_hex_decode_rejects_odd_length_and_non_hex_inputs(
        prefix in "[0-9a-f]{0,32}",
        bad_char in prop_oneof![Just('g'), Just('z'), Just('G'), Just('-'), Just(' ')],
    ) {
        let odd = format!("{prefix}a");
        if odd.len() % 2 == 1 {
            prop_assert_eq!(decode_hex(&odd), None);
        }

        let invalid_pair = format!("{prefix}{bad_char}0");
        if invalid_pair.len() % 2 == 0 {
            prop_assert_eq!(decode_hex(&invalid_pair), None);
        }
    }

    #[test]
    fn session_hex_decode_rejects_oversized_frame_input(
        extra_bytes in 1usize..=8,
    ) {
        let oversized_len = MAX_FRAME_BYTES
            .saturating_add(extra_bytes)
            .saturating_mul(2);
        let oversized = "a".repeat(oversized_len);
        prop_assert_eq!(decode_hex(&oversized), None);
    }

    #[test]
    fn migration_out_record_json_roundtrips_all_fields(
        at_secs in any::<u64>(),
        journal_entries in any::<u64>(),
        journal_digest in "[0-9a-f]{64}",
        source in "[0-9a-f]{64}",
        file_stem in "[a-z][a-z0-9_-]{1,20}",
    ) {
        let record = MigrationOut {
            at_secs,
            journal_entries,
            journal_digest,
            source,
            file: PathBuf::from(format!("/tmp/{file_stem}.export")),
        };
        let encoded = serde_json::to_string(&record)
            .map_err(|err| TestCaseError::fail(format!("serialize MigrationOut: {err}")))?;
        let decoded: MigrationOut = serde_json::from_str(&encoded)
            .map_err(|err| TestCaseError::fail(format!("deserialize MigrationOut: {err}")))?;
        prop_assert_eq!(decoded, record);
    }
}
