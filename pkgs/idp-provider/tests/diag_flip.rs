//! TEMPORARY diagnostic for #17525 — not part of the fix.
use base64::{Engine as _, engine::general_purpose::STANDARD as B64};
use idp_provider::cert_thumbprint_sha256;
use idp_provider::saml::MetadataSigner;
use rsa::{RsaPrivateKey, pkcs1::DecodeRsaPrivateKey};
use samael::{
    crypto::{CertificateDer, Crypto, CryptoProvider},
    idp::{IdentityProvider, KeyType, Rsa},
};

fn gen(common_name: &str) -> (RsaPrivateKey, Vec<u8>, CertificateDer) {
    let idp = IdentityProvider::generate_new(KeyType::Rsa(Rsa::Rsa2048)).unwrap();
    let cert = idp
        .create_certificate(&samael::idp::CertificateParams {
            common_name,
            issuer_name: common_name,
            days_until_expiration: 1,
        })
        .unwrap();
    let key = RsaPrivateKey::from_pkcs1_der(&idp.export_private_key_der().unwrap()).unwrap();
    (key, cert.der_data().to_vec(), cert)
}

#[test]
fn diag_flip() {
    let (old_key, old_der, old_cert) = gen("old-idp");
    let (new_key, new_der, new_cert) = gen("new-idp");
    let kid_new = cert_thumbprint_sha256(&new_der);
    let signer = MetadataSigner::from_pairs(
        "https://idp.example",
        &[(old_key, old_der.clone()), (new_key, new_der.clone())],
        Some(&kid_new),
    )
    .unwrap();
    let response = signer
        .signed_response(
            "account-123",
            "https://sp.example/entity",
            "http://127.0.0.1:8914/saml/acs",
            "_request-1",
            &[],
        )
        .unwrap();
    println!("contains new single-line: {}", response.contains(&B64.encode(&new_der)));
    println!("contains old single-line: {}", response.contains(&B64.encode(&old_der)));
    let stripped: String = response.chars().filter(|c| !c.is_whitespace()).collect();
    println!("contains new after ws-strip: {}", stripped.contains(&B64.encode(&new_der)));
    println!("contains old after ws-strip: {}", stripped.contains(&B64.encode(&old_der)));
    for (i, part) in response.split("<ds:X509Certificate>").enumerate() {
        if i > 0 {
            let cert_text: String = part.chars().take(90).collect();
            println!("X509Certificate[{i}]: {cert_text:?}");
        }
    }
    println!("verify new: {:?}", Crypto::verify_signed_xml(&response, &new_cert, Some("ID")).is_ok());
    println!("verify old: {:?}", Crypto::verify_signed_xml(&response, &old_cert, Some("ID")).is_ok());
    println!("response len: {}", response.len());
}
