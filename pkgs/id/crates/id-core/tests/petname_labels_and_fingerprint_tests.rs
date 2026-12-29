#![cfg(feature = "world-state")]
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    missing_docs,
    missing_debug_implementations
)]

use id_core::petname::{Contact, Label, fingerprint, labels};

#[test]
fn labels_disambiguate_shared_skeletons_and_mark_alleged_unverified() {
    assert_eq!(fingerprint("abcdef0123456789"), "abcdef");
    assert_eq!(fingerprint("abc"), "abc");

    let contacts = [
        Contact {
            id: "aa11119999",
            alleged: "Alice",
            petname: Some("Friend"),
        },
        Contact {
            id: "bb22229999",
            alleged: "Bob",
            petname: Some("PayPal"),
        },
        Contact {
            id: "cc33339999",
            alleged: "Carol",
            petname: Some("PayPa1"),
        },
        Contact {
            id: "dd44449999",
            alleged: "Dave",
            petname: None,
        },
    ];
    let rendered = labels(&contacts);
    assert_eq!(rendered[0], Label::Petname("Friend".into()));
    assert_eq!(rendered[0].text(), "Friend");

    assert_eq!(
        rendered[1],
        Label::SharedPetname {
            name: "PayPal".into(),
            fingerprint: "bb2222".into(),
        }
    );
    assert_eq!(rendered[1].text(), "PayPal bb2222");

    assert_eq!(
        rendered[2],
        Label::SharedPetname {
            name: "PayPa1".into(),
            fingerprint: "cc3333".into(),
        }
    );
    assert_eq!(
        rendered[3],
        Label::Alleged {
            name: "Dave".into(),
            fingerprint: "dd4444".into(),
        }
    );
    assert_eq!(rendered[3].text(), "Dave (unverified dd4444)");
}
