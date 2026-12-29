#![allow(clippy::unwrap_used, clippy::expect_used)]

use fleet_cert::format::{
    CERT_LABEL, Encoding, PRIVATE_KEY_LABEL, certificate_der, detect, verify,
};

#[test]
fn format_encoding_detection_and_invalid_input() {
    assert_eq!(CERT_LABEL, "CERTIFICATE");
    assert_eq!(PRIVATE_KEY_LABEL, "PRIVATE KEY");

    assert_eq!(Encoding::parse("pem").unwrap(), Encoding::Pem);
    assert_eq!(Encoding::parse("der").unwrap(), Encoding::Der);
    assert_eq!(Encoding::Pem.as_str(), "pem");
    assert_eq!(Encoding::Der.as_str(), "der");
    assert!(Encoding::parse("xml").is_err());

    assert_eq!(
        detect(b"-----BEGIN CERTIFICATE-----\nAAAA\n-----END CERTIFICATE-----\n"),
        Encoding::Pem
    );
    assert_eq!(detect(&[0x30, 0x82, 0x01, 0x00]), Encoding::Der);

    assert!(certificate_der(b"garbage").is_err());
    assert!(verify(b"garbage").is_err());
}
