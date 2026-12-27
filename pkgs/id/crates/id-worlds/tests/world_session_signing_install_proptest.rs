//! Property-based tests for `world_session` module signing and pre-join
//! install/download session guards (Refs #20785).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

use std::collections::VecDeque;

use ed25519_dalek::{Signer as _, SigningKey};
use id_worlds::world::{WorldCore, WorldHandle, WorldLimits};
use id_worlds::world_hub::WorldHub;
use id_worlds::world_session::{
    Inbound, SessionIo, WorldService, module_hash, module_signing_message, run_session, secret_eq,
};
use proptest::prelude::*;
use serde_json::{Value, json};

const MODULE_SIGNING_DOMAIN: &[u8] = b"developing-today/id-world-module/v1\0";

struct MockSessionIo {
    inbound: VecDeque<Inbound>,
    outbound: Vec<String>,
}

impl MockSessionIo {
    fn from_frames(frames: Vec<Value>) -> Self {
        let mut inbound: VecDeque<Inbound> = frames
            .into_iter()
            .map(|frame| Inbound::Text(frame.to_string()))
            .collect();
        inbound.push_back(Inbound::Closed);
        Self {
            inbound,
            outbound: Vec::new(),
        }
    }
}

impl SessionIo for MockSessionIo {
    async fn recv(&mut self) -> Inbound {
        self.inbound.pop_front().unwrap_or(Inbound::Closed)
    }

    async fn send(&mut self, frame: String) -> bool {
        self.outbound.push(frame);
        true
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn signing_domain_separation_and_ed25519_strict_verify(
        seed in any::<[u8; 32]>(),
        wasm in prop::collection::vec(any::<u8>(), 1..256),
        flip_idx in any::<usize>(),
        flip_bit in 0u8..8,
    ) {
        let hash = module_hash(&wasm);
        prop_assert_eq!(hash.len(), 64);
        prop_assert!(hash.bytes().all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase()));
        let recomputed_hash = module_hash(&wasm);
        prop_assert_eq!(hash.as_str(), recomputed_hash.as_str());

        let msg = module_signing_message(&wasm);
        prop_assert_eq!(msg.len(), MODULE_SIGNING_DOMAIN.len() + 32);
        prop_assert!(msg.starts_with(MODULE_SIGNING_DOMAIN));
        let blake3_digest = blake3::hash(&wasm);
        prop_assert_eq!(&msg[MODULE_SIGNING_DOMAIN.len()..], blake3_digest.as_bytes());

        let signing_key = SigningKey::from_bytes(&seed);
        let verifying_key = signing_key.verifying_key();
        let signature = signing_key.sign(&msg);
        prop_assert!(verifying_key.verify_strict(&msg, &signature).is_ok());

        // Flipping any single bit in the module payload changes both hash and
        // signing message and invalidates strict Ed25519 verification.
        let mut tampered = wasm.clone();
        let idx = flip_idx % tampered.len();
        tampered[idx] ^= 1u8 << flip_bit;
        prop_assert_ne!(module_hash(&tampered), hash);
        let tampered_msg = module_signing_message(&tampered);
        prop_assert_ne!(tampered_msg.as_slice(), msg.as_slice());
        prop_assert!(verifying_key.verify_strict(&tampered_msg, &signature).is_err());
    }

    #[test]
    fn secret_eq_reflexive_symmetric_and_bit_flip_sensitive(
        secret in prop::collection::vec(any::<u8>(), 1..128),
        extra in any::<u8>(),
        flip_idx in any::<usize>(),
        flip_bit in 0u8..8,
    ) {
        prop_assert!(secret_eq(&secret, &secret));

        let mut extended = secret.clone();
        extended.push(extra);
        prop_assert!(!secret_eq(&secret, &extended));
        prop_assert!(!secret_eq(&extended, &secret));

        let mut mutated = secret.clone();
        let idx = flip_idx % mutated.len();
        mutated[idx] ^= 1u8 << flip_bit;
        prop_assert!(!secret_eq(&secret, &mutated));
        prop_assert!(!secret_eq(&mutated, &secret));
    }

    #[test]
    fn install_session_rejects_bad_admin_token_invalid_size_and_bad_hash(
        bad_token in "[a-zA-Z0-9]{1,24}",
        bad_hash in "[g-z]{1,64}",
        seed in any::<u64>(),
    ) {
        prop_assume!(bad_token != "expected-admin-secret");

        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();

        rt.block_on(async move {
            let core = WorldCore::new("lobby", WorldLimits::default()).unwrap();
            let hub = WorldHub::single(WorldService::new(
                WorldHandle::spawn(core),
                Some("expected-admin-secret".to_owned()),
            ));

            // 1. Pre-join install_begin with wrong admin token is denied.
            let mut io_bad_tok = MockSessionIo::from_frames(vec![json!({
                "type": "install_begin",
                "admin_token": bad_token,
                "total_bytes": 16,
                "module_hash": null,
                "seed": seed,
            })]);
            run_session(&hub, &mut io_bad_tok).await;
            assert_eq!(io_bad_tok.outbound.len(), 1);
            let err1: Value = serde_json::from_str(&io_bad_tok.outbound[0]).unwrap();
            assert_eq!(err1.get("type").and_then(|v| v.as_str()), Some("error"));
            assert_eq!(
                err1.get("message").and_then(|v| v.as_str()),
                Some("module install denied")
            );

            // 2. Pre-join install_begin with zero total_bytes or non-hex hash is rejected.
            let mut io_bad_size = MockSessionIo::from_frames(vec![json!({
                "type": "install_begin",
                "admin_token": "expected-admin-secret",
                "total_bytes": 0,
                "module_hash": bad_hash,
                "seed": seed,
            })]);
            run_session(&hub, &mut io_bad_size).await;
            assert_eq!(io_bad_size.outbound.len(), 1);
            let err2: Value = serde_json::from_str(&io_bad_size.outbound[0]).unwrap();
            assert_eq!(err2.get("type").and_then(|v| v.as_str()), Some("error"));
            assert_eq!(
                err2.get("message").and_then(|v| v.as_str()),
                Some("invalid module size or content hash")
            );

            // 3. Pre-join download_module_admin with wrong token is denied.
            let mut io_dl_bad = MockSessionIo::from_frames(vec![json!({
                "type": "download_module_admin",
                "admin_token": bad_token,
                "module_hash": "0".repeat(64),
            })]);
            run_session(&hub, &mut io_dl_bad).await;
            assert_eq!(io_dl_bad.outbound.len(), 1);
            let err3: Value = serde_json::from_str(&io_dl_bad.outbound[0]).unwrap();
            assert_eq!(err3.get("type").and_then(|v| v.as_str()), Some("error"));
            assert_eq!(
                err3.get("message").and_then(|v| v.as_str()),
                Some("admin denied")
            );

            // 4. Pre-join download_module_admin with valid token for missing hash reports absent.
            let mut io_dl_missing = MockSessionIo::from_frames(vec![json!({
                "type": "download_module_admin",
                "admin_token": "expected-admin-secret",
                "module_hash": "0".repeat(64),
            })]);
            run_session(&hub, &mut io_dl_missing).await;
            assert_eq!(io_dl_missing.outbound.len(), 1);
            let err4: Value = serde_json::from_str(&io_dl_missing.outbound[0]).unwrap();
            assert_eq!(err4.get("type").and_then(|v| v.as_str()), Some("error"));
            assert_eq!(
                err4.get("message").and_then(|v| v.as_str()),
                Some("the host does not hold a module with that hash")
            );
        });
    }
}
