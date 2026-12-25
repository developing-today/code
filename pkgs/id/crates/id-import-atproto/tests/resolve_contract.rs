#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_import_atproto::did::AtprotoKey;
use id_import_atproto::resolve::{DnsTxt, Fetcher, PLC_DIRECTORY, resolve_did_web, resolve_handle};
use serde_json::json;

struct StaticFetcher {
    expected_url: String,
    body: Vec<u8>,
}

impl Fetcher for StaticFetcher {
    fn get(&mut self, url: &str) -> Result<Vec<u8>, String> {
        if url == self.expected_url {
            Ok(self.body.clone())
        } else {
            Err(format!("unexpected url: {url}"))
        }
    }
}

struct StaticDns(Vec<String>);

impl DnsTxt for StaticDns {
    fn lookup_txt(&mut self, _name: &str) -> Result<Vec<String>, String> {
        Ok(self.0.clone())
    }
}

#[test]
fn resolve_did_web_and_handle_succeed_with_valid_responses() {
    assert_eq!(PLC_DIRECTORY, "https://plc.directory");

    let sk = p256::ecdsa::SigningKey::from_slice(&[3u8; 32]).unwrap();
    let compressed = sk.verifying_key().to_sec1_point(true);
    let mut raw = [0u8; 33];
    raw.copy_from_slice(compressed.as_bytes());
    let key = AtprotoKey::P256(raw);
    let mb = key.did_key().strip_prefix("did:key:").unwrap().to_owned();

    let doc = json!({
        "id": "did:web:alice.example",
        "alsoKnownAs": ["at://alice.example"],
        "verificationMethod": [{
            "id": "did:web:alice.example#atproto",
            "type": "Multikey",
            "controller": "did:web:alice.example",
            "publicKeyMultibase": mb
        }],
        "service": [{
            "id": "#atproto_pds",
            "type": "AtprotoPersonalDataServer",
            "serviceEndpoint": "https://pds.alice.example"
        }]
    });

    let mut fetcher = StaticFetcher {
        expected_url: "https://alice.example/.well-known/did.json".to_owned(),
        body: serde_json::to_vec(&doc).unwrap(),
    };
    let resolved = resolve_did_web(&mut fetcher, "did:web:alice.example").unwrap();
    assert_eq!(resolved.did, "did:web:alice.example");
    assert_eq!(resolved.repo_key, key);
    assert_eq!(resolved.pds_endpoint, "https://pds.alice.example");

    let mut dns = StaticDns(vec!["did=did:web:alice.example".to_owned()]);
    let did = resolve_handle(&mut fetcher, &mut dns, "alice.example").unwrap();
    assert_eq!(did, "did:web:alice.example");
}
