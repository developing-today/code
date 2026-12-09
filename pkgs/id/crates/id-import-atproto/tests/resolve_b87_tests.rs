#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeMap;

use id_import_atproto::did::AtprotoKey;
use id_import_atproto::error::Error;
use id_import_atproto::resolve::{
    DnsTxt, Fetcher, PLC_DIRECTORY, resolve_did_web, resolve_handle,
};

struct MapFetcher(BTreeMap<String, Vec<u8>>);

impl Fetcher for MapFetcher {
    fn get(&mut self, url: &str) -> std::result::Result<Vec<u8>, String> {
        self.0
            .get(url)
            .cloned()
            .ok_or_else(|| format!("not found: {url}"))
    }
}

struct MapDns(BTreeMap<String, Vec<String>>);

impl DnsTxt for MapDns {
    fn lookup_txt(&mut self, name: &str) -> std::result::Result<Vec<String>, String> {
        self.0
            .get(name)
            .cloned()
            .ok_or_else(|| format!("nxdomain: {name}"))
    }
}

fn sample_did_doc(did: &str) -> Vec<u8> {
    let mut compressed = [0u8; 33];
    compressed[0] = 0x02;
    compressed[32] = 0x09;
    let key = AtprotoKey::Secp256k1(compressed);
    let multibase = key.did_key().strip_prefix("did:key:").unwrap().to_string();

    serde_json::to_vec(&serde_json::json!({
        "id": did,
        "alsoKnownAs": ["at://alice.example.com"],
        "verificationMethod": [{
            "id": format!("{did}#atproto"),
            "type": "Multikey",
            "controller": did,
            "publicKeyMultibase": multibase
        }],
        "service": [{
            "id": "#atproto_pds",
            "type": "AtprotoPersonalDataServer",
            "serviceEndpoint": "https://pds.example.com"
        }]
    }))
    .unwrap()
}

#[test]
fn resolve_did_web_fetches_well_known_document() {
    assert_eq!(PLC_DIRECTORY, "https://plc.directory");
    let did = "did:web:alice.example.com";
    let mut fetcher = MapFetcher(BTreeMap::from([(
        "https://alice.example.com/.well-known/did.json".to_string(),
        sample_did_doc(did),
    )]));

    let identity = resolve_did_web(&mut fetcher, did).unwrap();
    assert_eq!(identity.did, did);
    assert_eq!(identity.pds_endpoint, "https://pds.example.com");
}

#[test]
fn resolve_did_web_rejects_mismatched_document_id() {
    let mut fetcher = MapFetcher(BTreeMap::from([(
        "https://alice.example.com/.well-known/did.json".to_string(),
        sample_did_doc("did:web:bob.example.com"),
    )]));

    let err = resolve_did_web(&mut fetcher, "did:web:alice.example.com").unwrap_err();
    assert!(matches!(err, Error::DidMismatch { .. }));
}

#[test]
fn resolve_handle_reads_dns_txt_atproto_record() {
    let mut dns = MapDns(BTreeMap::from([(
        "_atproto.alice.example.com".to_string(),
        vec!["did=did:plc:aliceb87".to_string()],
    )]));
    let mut fetcher = MapFetcher(BTreeMap::new());

    let did = resolve_handle(&mut dns, &mut fetcher, "alice.example.com").unwrap();
    assert_eq!(did, "did:plc:aliceb87");
}
