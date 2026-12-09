//! Contract tests for `atlas_core::cold_roundtrip`.

use atlas_core::cold_roundtrip::{cold_roundtrip_verify, sample_pack_request};
use atlas_core::cold_shard::SPAN_CODEC_NONE;

#[test]
fn sample_pack_request_passes_cold_roundtrip_verify() {
    let req = sample_pack_request(SPAN_CODEC_NONE);
    let run = cold_roundtrip_verify(&req).expect("sample pack request must roundtrip cleanly");
    assert!(run.report.spans_checked() > 0);
}
