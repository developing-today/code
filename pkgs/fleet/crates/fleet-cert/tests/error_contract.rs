#![allow(clippy::unwrap_used, clippy::expect_used)]

use fleet_cert::error::CertError;

#[test]
fn cert_error_constructors_exit_codes_and_display() {
    let usage = CertError::usage("bad flag");
    assert_eq!(usage.exit_code(), 2);
    assert!(usage.to_string().contains("bad flag"));

    for err in [
        CertError::policy("legacy blocked"),
        CertError::engine("sign failed"),
        CertError::manifest("corrupt json"),
        CertError::validation("chain expired"),
    ] {
        assert_eq!(err.exit_code(), 1);
        assert!(!err.to_string().is_empty());
    }

    let io_err: CertError = std::io::Error::new(std::io::ErrorKind::NotFound, "missing").into();
    assert_eq!(io_err.exit_code(), 1);
    assert!(io_err.to_string().contains("missing"));
}
