//! Contract tests for `WANTS_PROTOCOL.md` §2.2 (`Enforced Limits` — `kv.*` and `blob.*`
//! provider-specific limits):
//! - `kv.*`: `MAX_KV_KEY_BYTES` (`256`), `MAX_KV_VALUE_BYTES` (`8192`), `MAX_KV_ENTRIES` (`1024`),
//!   and `MAX_KV_TOTAL_BYTES` (`65536`)
//! - `blob.*`: `MAX_BLOB_ID_BYTES` (`64`), `MAX_BLOB_BYTES` (`4096`),
//!   `MAX_BLOB_ENCODED_BYTES` (`5464`, `4 * ((MAX_BLOB_BYTES + 2) / 3)`), `MAX_BLOBS` (`256`),
//!   and `MAX_BLOB_TOTAL_BYTES` (`262144`)
//!
//! Refs #2341, #31813.

use id_caps::world_caps::{
    MAX_BLOB_BYTES, MAX_BLOB_ENCODED_BYTES, MAX_BLOB_ID_BYTES, MAX_BLOB_TOTAL_BYTES, MAX_BLOBS,
    MAX_KV_ENTRIES, MAX_KV_KEY_BYTES, MAX_KV_TOTAL_BYTES, MAX_KV_VALUE_BYTES,
};

#[test]
fn kv_and_blob_limits_match_section_2_2() {
    assert_eq!(MAX_KV_KEY_BYTES, 256);
    assert_eq!(MAX_KV_VALUE_BYTES, 8_192);
    assert_eq!(MAX_KV_ENTRIES, 1_024);
    assert_eq!(MAX_KV_TOTAL_BYTES, 65_536);

    assert_eq!(MAX_BLOB_ID_BYTES, 64);
    assert_eq!(MAX_BLOB_BYTES, 4_096);
    assert_eq!(MAX_BLOB_ENCODED_BYTES, 5_464);
    assert_eq!(MAX_BLOB_ENCODED_BYTES, 4 * MAX_BLOB_BYTES.div_ceil(3));
    assert_eq!(MAX_BLOBS, 256);
    assert_eq!(MAX_BLOB_TOTAL_BYTES, 262_144);
}
