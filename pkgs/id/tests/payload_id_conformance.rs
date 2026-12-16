//! `PayloadId` and `EnvelopeId` content-id conformance oracles
//! (issue #10192).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::id_shape::HashProfile;
use id_core::signed_envelope::{EnvelopeId, PayloadId};

#[test]
fn payload_id_is_deterministic_collision_free_and_roundtrips_content_id() {
    let inputs: [&[u8]; 4] = [b"", b"a", b"ab", &[0x5a; 4096]];
    for profile in HashProfile::ALL {
        let mut ids = Vec::new();
        for data in inputs {
            let pid = PayloadId::of(profile, data).unwrap();
            let pid2 = PayloadId::of(profile, data).unwrap();
            assert_eq!(pid, pid2);
            let round = PayloadId::from_content_id(*pid.content_id());
            assert_eq!(round, pid);
            let eid = EnvelopeId::from_content_id(*pid.content_id());
            assert_eq!(eid.content_id(), pid.content_id());
            ids.push(pid);
        }
        for i in 0..ids.len() {
            for j in (i + 1)..ids.len() {
                assert_ne!(
                    ids[i], ids[j],
                    "distinct payloads must have distinct PayloadIds"
                );
            }
        }
    }
}
