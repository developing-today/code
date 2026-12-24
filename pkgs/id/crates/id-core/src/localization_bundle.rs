//! Signed localization bundles, `id.l10n.bundle/1`, and locale fallback
//! chains (#22934, IDEA-0641; builds on [`crate::localization`], #21857).
//!
//! [`crate::localization`] validates a community overlay against an app's
//! packaged catalog: its release, its format, which messages it may
//! translate and which variables they may use. This module adds the two
//! pieces that let such overlays travel between peers:
//!
//! - **Signed distribution.** A [`SignedL10nBundle`] wraps one
//!   [`CommunityOverlay`] with the app it targets, the publisher's Ed25519
//!   key and a signature over all of it. The overlay's `publisher_id` must
//!   be the key's own name ([`publisher_id_for`]), so the publisher a reader
//!   is shown is the key that signed, not a label anyone can type. A bundle
//!   is keyed by `(app_id, app_release, locale)` and named by the SHA-256 of
//!   its signed bytes ([`VerifiedBundle::bundle_id`]), so two copies of one
//!   bundle are recognisably the same record wherever they were fetched.
//!   [`admit_bundle`] verifies the signature, checks the bundle targets the
//!   catalog's app, and then runs the catalog's own overlay validation.
//!   Nothing in a bundle changes the packaged catalog or its content IDs.
//! - **Locale fallback.** [`locale_fallback_chain`] turns a requested tag
//!   into the tags to try, most specific first (`sr-Latn-RS` →
//!   `sr-Latn-RS`, `sr-Latn`, `sr`), and [`resolve_with_fallback`] walks
//!   it across the reader's selected overlays before falling back to the
//!   packaged base. A message an overlay lacks falls through to the next
//!   overlay in the chain, never to an overlay for an unrelated language.
//!
//! Fluent (`fluent/1`) is the one catalog format here, as in
//! [`crate::localization`]; `MessageFormat` 2 stays out until it has a
//! production Rust formatter (see `pkgs/id/book/design/first-apps.md`).

use std::str::FromStr as _;

use ed25519_dalek::{Signature, Signer as _, SigningKey, VerifyingKey};
use serde::{Deserialize, Serialize};
use sha2::{Digest as _, Sha256};
use thiserror::Error;
use unic_langid::LanguageIdentifier;

use crate::hex::hex_encode;
use crate::localization::{
    CommunityOverlay, LocalizationError, MessageArguments, MessageCatalog, ResolutionStatus,
    ResolvedMessage, ValidatedOverlay,
};

/// The bundle's schema name.
pub const L10N_BUNDLE_SCHEMA: &str = "id.l10n.bundle/1";

/// Domain string prefixed to every signed preimage.
const SIGNING_DOMAIN: &str = "id/l10n-bundle/v1";

/// The prefix of a publisher ID derived from an Ed25519 key.
const PUBLISHER_PREFIX: &str = "ed25519:";

/// The prefix of a bundle ID.
const BUNDLE_ID_PREFIX: &str = "l10n:";

/// One community overlay as it travels: the app it targets, the overlay,
/// the publisher's key and the publisher's signature, all as text so the
/// bundle can be stored and fetched as one JSON document.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SignedL10nBundle {
    /// [`L10N_BUNDLE_SCHEMA`].
    pub schema: String,
    /// The application whose catalog the overlay translates.
    pub app_id: String,
    /// The overlay; its `publisher_id` is the signing key's name.
    pub overlay: CommunityOverlay,
    /// The publisher's Ed25519 public key, as 64 lowercase hex digits.
    pub publisher_key: String,
    /// The signature over the bundle, as 128 lowercase hex digits.
    pub signature: String,
}

/// A bundle whose signature and publisher binding checked out. Its overlay
/// still has to pass the catalog's validation ([`admit_bundle`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VerifiedBundle {
    /// The application the overlay targets.
    pub app_id: String,
    /// The signed overlay.
    pub overlay: CommunityOverlay,
    /// The publisher's key.
    pub publisher_key: [u8; 32],
    /// `l10n:` and the SHA-256 of the signed bytes, in hex.
    pub bundle_id: String,
}

/// A bundle admitted against a catalog: verified, aimed at the catalog's
/// app, and accepted by its overlay validation.
#[derive(Clone, Debug)]
pub struct AdmittedBundle {
    /// The bundle's identity ([`VerifiedBundle::bundle_id`]).
    pub bundle_id: String,
    /// The publisher's key.
    pub publisher_key: [u8; 32],
    /// The overlay, ready to pass to [`MessageCatalog::resolve`] or
    /// [`resolve_with_fallback`].
    pub overlay: ValidatedOverlay,
}

/// Why a bundle was refused.
#[derive(Clone, Debug, PartialEq, Eq, Error)]
pub enum BundleError {
    /// The bundle names another schema.
    #[error("unsupported localization bundle schema {0:?}")]
    Schema(String),
    /// A required field is empty.
    #[error("localization bundle field {0} is empty")]
    Empty(&'static str),
    /// The key or signature is not well-formed hex of the right length,
    /// or the key is not a valid Ed25519 point.
    #[error("localization bundle {0} is malformed")]
    Malformed(&'static str),
    /// The overlay's publisher ID is not the signing key's name.
    #[error("overlay publisher {found:?} is not the signing key {expected:?}")]
    PublisherMismatch {
        /// The publisher ID the signing key implies.
        expected: String,
        /// The publisher ID the overlay carries.
        found: String,
    },
    /// The signature does not verify.
    #[error("localization bundle signature does not verify")]
    Signature,
    /// The bundle targets another application than the catalog's.
    #[error("bundle targets app {found:?}, not {expected:?}")]
    WrongApp {
        /// The catalog's application.
        expected: String,
        /// The bundle's application.
        found: String,
    },
    /// The catalog refused the overlay.
    #[error(transparent)]
    Overlay(#[from] LocalizationError),
}

/// The publisher ID a key signs as: `ed25519:` and the key in hex.
#[must_use]
pub fn publisher_id_for(key: &VerifyingKey) -> String {
    format!("{PUBLISHER_PREFIX}{}", hex_encode(key.as_bytes()))
}

impl SignedL10nBundle {
    /// Signs `overlay` for `app_id` with `key`.
    ///
    /// # Errors
    ///
    /// [`BundleError::PublisherMismatch`] when the overlay's `publisher_id`
    /// is not [`publisher_id_for`] the key, and [`BundleError::Empty`] when
    /// the app ID is empty.
    pub fn sign(
        app_id: impl Into<String>,
        overlay: CommunityOverlay,
        key: &SigningKey,
    ) -> Result<Self, BundleError> {
        let app_id = app_id.into();
        if app_id.trim().is_empty() {
            return Err(BundleError::Empty("app_id"));
        }
        let verifying_key = key.verifying_key();
        check_publisher(&overlay, &verifying_key)?;
        let signature = key.sign(&preimage(L10N_BUNDLE_SCHEMA, &app_id, &overlay));
        Ok(Self {
            schema: L10N_BUNDLE_SCHEMA.to_owned(),
            app_id,
            overlay,
            publisher_key: hex_encode(verifying_key.as_bytes()),
            signature: hex_encode(&signature.to_bytes()),
        })
    }

    /// Checks the schema, the key, the publisher binding and the signature.
    ///
    /// # Errors
    ///
    /// The [`BundleError`] naming the first check that failed.
    pub fn verify(&self) -> Result<VerifiedBundle, BundleError> {
        if self.schema != L10N_BUNDLE_SCHEMA {
            return Err(BundleError::Schema(self.schema.clone()));
        }
        if self.app_id.trim().is_empty() {
            return Err(BundleError::Empty("app_id"));
        }
        let key_bytes: [u8; 32] =
            parse_hex(&self.publisher_key).ok_or(BundleError::Malformed("publisher_key"))?;
        let signature: [u8; 64] =
            parse_hex(&self.signature).ok_or(BundleError::Malformed("signature"))?;
        let key = VerifyingKey::from_bytes(&key_bytes)
            .map_err(|_error| BundleError::Malformed("publisher_key"))?;
        check_publisher(&self.overlay, &key)?;
        let signed = preimage(&self.schema, &self.app_id, &self.overlay);
        key.verify_strict(&signed, &Signature::from_bytes(&signature))
            .map_err(|_error| BundleError::Signature)?;
        Ok(VerifiedBundle {
            app_id: self.app_id.clone(),
            overlay: self.overlay.clone(),
            publisher_key: key_bytes,
            bundle_id: format!("{BUNDLE_ID_PREFIX}{}", hex_encode(&Sha256::digest(&signed))),
        })
    }
}

/// Verifies `bundle`, checks it targets `catalog`'s app, and validates its
/// overlay against the catalog.
///
/// # Errors
///
/// A [`BundleError`] from verification, [`BundleError::WrongApp`], or the
/// catalog's refusal as [`BundleError::Overlay`].
pub fn admit_bundle(
    catalog: &MessageCatalog,
    bundle: &SignedL10nBundle,
) -> Result<AdmittedBundle, BundleError> {
    let verified = bundle.verify()?;
    if verified.app_id != catalog.app_id() {
        return Err(BundleError::WrongApp {
            expected: catalog.app_id().to_owned(),
            found: verified.app_id,
        });
    }
    let overlay = catalog.validate_overlay(verified.overlay)?;
    Ok(AdmittedBundle {
        bundle_id: verified.bundle_id,
        publisher_key: verified.publisher_key,
        overlay,
    })
}

/// The locales to try for `requested`, most specific first: the tag
/// itself, then without variants, then without region, then the language
/// alone. Repeats are dropped.
///
/// # Errors
///
/// [`LocalizationError::InvalidLocale`] when `requested` is not a valid tag.
pub fn locale_fallback_chain(
    requested: &str,
) -> Result<Vec<LanguageIdentifier>, LocalizationError> {
    let full = LanguageIdentifier::from_str(requested)
        .map_err(|_error| LocalizationError::InvalidLocale(requested.to_owned()))?;
    let mut chain = vec![full.clone()];
    let mut push = |locale: LanguageIdentifier| {
        if !chain.contains(&locale) {
            chain.push(locale);
        }
    };
    let mut without_variants = full;
    without_variants.clear_variants();
    push(without_variants.clone());
    let mut without_region = without_variants;
    without_region.region = None;
    push(without_region.clone());
    let mut language_only = without_region;
    language_only.script = None;
    push(language_only);
    Ok(chain)
}

/// Resolves `message_id` for `requested`, walking its fallback chain across
/// `overlays` (in the reader's order of preference) before the packaged
/// base.
///
/// The result's `requested_locale` is `requested` and its
/// `resolved_locale` is the locale that supplied the text. When the base
/// supplies it, the status says why: [`ResolutionStatus::PackagedBase`]
/// when the base locale is on the chain, [`ResolutionStatus::MissingMessageFallback`]
/// when an overlay on the chain lacked the message, and
/// [`ResolutionStatus::UnsupportedLocaleFallback`] otherwise, including for a
/// tag that does not parse.
///
/// # Errors
///
/// The catalog's [`LocalizationError`] for an unknown message, an overlay
/// from another app, or a formatting failure.
pub fn resolve_with_fallback(
    catalog: &MessageCatalog,
    requested: &str,
    overlays: &[&ValidatedOverlay],
    message_id: &str,
    arguments: &MessageArguments,
) -> Result<ResolvedMessage, LocalizationError> {
    let chain = locale_fallback_chain(requested).unwrap_or_default();
    let mut overlay_lacked_message = false;
    for locale in &chain {
        for overlay in overlays.iter().filter(|overlay| overlay.locale() == locale) {
            let resolved =
                catalog.resolve(&locale.to_string(), Some(*overlay), message_id, arguments)?;
            if resolved.status == ResolutionStatus::CommunityOverlay {
                return Ok(ResolvedMessage {
                    requested_locale: requested.to_owned(),
                    ..resolved
                });
            }
            overlay_lacked_message = true;
        }
    }
    let base = catalog.base_locale().to_string();
    let resolved = catalog.resolve(&base, None, message_id, arguments)?;
    let status = if overlay_lacked_message {
        ResolutionStatus::MissingMessageFallback
    } else if chain.contains(catalog.base_locale()) {
        ResolutionStatus::PackagedBase
    } else {
        ResolutionStatus::UnsupportedLocaleFallback
    };
    Ok(ResolvedMessage {
        requested_locale: requested.to_owned(),
        status,
        ..resolved
    })
}

fn check_publisher(overlay: &CommunityOverlay, key: &VerifyingKey) -> Result<(), BundleError> {
    let expected = publisher_id_for(key);
    if overlay.publisher_id == expected {
        Ok(())
    } else {
        Err(BundleError::PublisherMismatch {
            expected,
            found: overlay.publisher_id.clone(),
        })
    }
}

/// The signed bytes: the domain, then each field length-prefixed (u64,
/// big-endian) in a fixed order, so no two field lists share a preimage.
fn preimage(schema: &str, app_id: &str, overlay: &CommunityOverlay) -> Vec<u8> {
    let fields = [
        schema,
        app_id,
        &overlay.overlay_id,
        &overlay.publisher_id,
        &overlay.locale,
        &overlay.app_release,
        &overlay.format_version,
        &overlay.source,
    ];
    let mut bytes = SIGNING_DOMAIN.as_bytes().to_vec();
    bytes.push(0);
    for field in fields {
        bytes.extend_from_slice(&u64::try_from(field.len()).unwrap_or(u64::MAX).to_be_bytes());
        bytes.extend_from_slice(field.as_bytes());
    }
    bytes
}

/// Parses exactly `N` bytes of lowercase hex.
fn parse_hex<const N: usize>(text: &str) -> Option<[u8; N]> {
    let digits = text.as_bytes();
    if digits.len() != N * 2 {
        return None;
    }
    let mut bytes = [0_u8; N];
    for (byte, pair) in bytes.iter_mut().zip(digits.as_chunks::<2>().0) {
        *byte = (hex_digit(pair[0])? << 4) | hex_digit(pair[1])?;
    }
    Some(bytes)
}

const fn hex_digit(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::expect_used, clippy::unwrap_used, clippy::panic)]

    use std::collections::BTreeSet;

    use super::*;
    use crate::localization::{FLUENT_FORMAT_VERSION, MessageProvenance};

    fn catalog() -> MessageCatalog {
        MessageCatalog::new(
            "checklist",
            "0.1.0",
            FLUENT_FORMAT_VERSION,
            "en",
            "empty-state = No items yet\ndone-label = Done\nadd-action = Add item\n",
            BTreeSet::from(["empty-state".to_owned(), "done-label".to_owned()]),
            BTreeSet::from(["add-action".to_owned()]),
        )
        .expect("catalog is valid")
    }

    fn key(seed: u8) -> SigningKey {
        SigningKey::from_bytes(&[seed; 32])
    }

    fn overlay(key: &SigningKey, locale: &str, source: &str) -> CommunityOverlay {
        CommunityOverlay {
            overlay_id: format!("checklist-{locale}"),
            publisher_id: publisher_id_for(&key.verifying_key()),
            locale: locale.to_owned(),
            app_release: "0.1.0".to_owned(),
            format_version: FLUENT_FORMAT_VERSION.to_owned(),
            source: source.to_owned(),
        }
    }

    fn bundle(seed: u8, locale: &str, source: &str) -> SignedL10nBundle {
        let key = key(seed);
        SignedL10nBundle::sign("checklist", overlay(&key, locale, source), &key)
            .expect("bundle signs")
    }

    #[test]
    fn a_signed_bundle_round_trips_through_json_and_is_admitted() {
        // Oracle (#22934): a bundle signed by its publisher survives a JSON
        // round trip, verifies, names itself by the hash of its signed bytes,
        // and is admitted by the catalog; its overlay then supplies text with
        // the key-derived publisher as provenance.
        let catalog = catalog();
        let signed = bundle(7, "fr", "empty-state = Aucun élément\n");
        let json = serde_json::to_string(&signed).unwrap();
        let decoded: SignedL10nBundle = serde_json::from_str(&json).unwrap();
        assert_eq!(decoded, signed);

        let verified = decoded.verify().expect("bundle verifies");
        assert!(verified.bundle_id.starts_with("l10n:"));
        assert_eq!(verified.bundle_id.len(), "l10n:".len() + 64);
        assert_eq!(verified.publisher_key, *key(7).verifying_key().as_bytes());

        let admitted = admit_bundle(&catalog, &decoded).expect("bundle is admitted");
        assert_eq!(admitted.bundle_id, verified.bundle_id);
        let resolved = catalog
            .resolve(
                "fr",
                Some(&admitted.overlay),
                "empty-state",
                &MessageArguments::new(),
            )
            .unwrap();
        assert_eq!(resolved.text, "Aucun élément");
        let MessageProvenance::Community { publisher_id, .. } = resolved.provenance else {
            panic!("an overlay message carries community provenance");
        };
        assert_eq!(publisher_id, publisher_id_for(&key(7).verifying_key()));
    }

    #[test]
    fn any_change_to_a_signed_field_breaks_the_signature() {
        // Oracle (#22934): the signature covers the app, every overlay field
        // and the schema; changing any one of them is refused.
        let signed = bundle(7, "fr", "empty-state = Aucun élément\n");
        let tampered: [fn(&mut SignedL10nBundle); 6] = [
            |bundle| bundle.app_id = "other-app".to_owned(),
            |bundle| bundle.overlay.overlay_id = "renamed".to_owned(),
            |bundle| bundle.overlay.locale = "fr-CA".to_owned(),
            |bundle| bundle.overlay.app_release = "0.2.0".to_owned(),
            |bundle| bundle.overlay.source = "empty-state = Rien\n".to_owned(),
            |bundle| bundle.overlay.format_version = "fluent/2".to_owned(),
        ];
        for tamper in tampered {
            let mut copy = signed.clone();
            tamper(&mut copy);
            assert_eq!(copy.verify(), Err(BundleError::Signature), "{copy:?}");
        }
        let mut wrong_schema = signed;
        wrong_schema.schema = "id.l10n.bundle/2".to_owned();
        assert_eq!(
            wrong_schema.verify(),
            Err(BundleError::Schema("id.l10n.bundle/2".to_owned()))
        );
    }

    #[test]
    fn the_publisher_shown_is_the_key_that_signed() {
        // Oracle (#22934): an overlay cannot claim a publisher other than its
        // signing key, at signing or at verification, and a bundle re-signed
        // by another key under the first key's name is refused.
        let honest = key(7);
        let other = key(9);
        let mut claimed = overlay(&honest, "fr", "empty-state = Aucun élément\n");
        claimed.publisher_id = "community:fr-reviewers".to_owned();
        assert!(matches!(
            SignedL10nBundle::sign("checklist", claimed, &honest),
            Err(BundleError::PublisherMismatch { .. })
        ));

        let mut swapped = bundle(7, "fr", "empty-state = Aucun élément\n");
        swapped.publisher_key = hex_encode(other.verifying_key().as_bytes());
        assert!(matches!(
            swapped.verify(),
            Err(BundleError::PublisherMismatch { .. })
        ));

        let mut forged = bundle(9, "fr", "empty-state = Aucun élément\n");
        forged.overlay.publisher_id = publisher_id_for(&honest.verifying_key());
        forged.publisher_key = hex_encode(honest.verifying_key().as_bytes());
        assert_eq!(forged.verify(), Err(BundleError::Signature));
    }

    #[test]
    fn malformed_keys_and_signatures_are_refused() {
        let signed = bundle(7, "fr", "empty-state = Aucun élément\n");
        for bad in ["", "00", &signed.publisher_key.to_uppercase()] {
            let mut copy = signed.clone();
            copy.publisher_key = bad.to_owned();
            assert_eq!(
                copy.verify(),
                Err(BundleError::Malformed("publisher_key")),
                "{bad:?}"
            );
        }
        let mut short = signed;
        short.signature.pop();
        assert_eq!(short.verify(), Err(BundleError::Malformed("signature")));
    }

    #[test]
    fn a_bundle_for_another_app_or_a_protected_message_is_not_admitted() {
        // Oracle (#22934): a valid signature is not enough. A bundle aimed at
        // another app is refused before validation, and one that translates a
        // protected action is refused by the catalog's own rules.
        let catalog = catalog();
        let key = key(7);
        let elsewhere = SignedL10nBundle::sign(
            "notes",
            overlay(&key, "fr", "empty-state = Aucun élément\n"),
            &key,
        )
        .unwrap();
        assert!(matches!(
            admit_bundle(&catalog, &elsewhere),
            Err(BundleError::WrongApp { .. })
        ));
        let protected = bundle(7, "fr", "add-action = Ajouter\n");
        assert_eq!(
            admit_bundle(&catalog, &protected).unwrap_err(),
            BundleError::Overlay(LocalizationError::ProtectedMessage("add-action".to_owned()))
        );
    }

    #[test]
    fn fallback_chains_go_from_most_to_least_specific() {
        let names = |tag: &str| {
            locale_fallback_chain(tag)
                .unwrap()
                .iter()
                .map(ToString::to_string)
                .collect::<Vec<_>>()
        };
        assert_eq!(names("sr-Latn-RS"), ["sr-Latn-RS", "sr-Latn", "sr"]);
        assert_eq!(names("pt-BR"), ["pt-BR", "pt"]);
        assert_eq!(names("de-CH-1996"), ["de-CH-1996", "de-CH", "de"]);
        assert_eq!(names("ar"), ["ar"]);
        assert_eq!(
            locale_fallback_chain("not a tag!"),
            Err(LocalizationError::InvalidLocale("not a tag!".to_owned()))
        );
    }

    #[test]
    fn resolution_walks_the_chain_before_the_base() {
        // Oracle (#22934): a reader asking for fr-CA with a fr-CA overlay and
        // a fr overlay gets the fr-CA text where it exists, the fr text where
        // only fr has the message, and the base where neither does, each
        // with the locale that supplied it and the reader's request kept.
        let catalog = catalog();
        let regional = admit_bundle(&catalog, &bundle(7, "fr-CA", "empty-state = Pas d'items\n"))
            .unwrap()
            .overlay;
        let general = admit_bundle(
            &catalog,
            &bundle(
                8,
                "fr",
                "empty-state = Aucun élément\ndone-label = Terminé\n",
            ),
        )
        .unwrap()
        .overlay;
        let overlays = [&general, &regional];
        let none = MessageArguments::new();

        let empty =
            resolve_with_fallback(&catalog, "fr-CA", &overlays, "empty-state", &none).unwrap();
        assert_eq!(
            (
                empty.text.as_str(),
                empty.resolved_locale.as_str(),
                empty.requested_locale.as_str()
            ),
            ("Pas d'items", "fr-CA", "fr-CA")
        );
        assert_eq!(empty.status, ResolutionStatus::CommunityOverlay);

        let done =
            resolve_with_fallback(&catalog, "fr-CA", &overlays, "done-label", &none).unwrap();
        assert_eq!(
            (done.text.as_str(), done.resolved_locale.as_str()),
            ("Terminé", "fr")
        );

        let add = resolve_with_fallback(&catalog, "fr-CA", &overlays, "add-action", &none).unwrap();
        assert_eq!(
            (add.text.as_str(), add.resolved_locale.as_str()),
            ("Add item", "en")
        );
        assert_eq!(add.status, ResolutionStatus::MissingMessageFallback);
        assert_eq!(add.requested_locale, "fr-CA");
    }

    #[test]
    fn same_locale_overlay_order_and_provenance_are_per_message() {
        let catalog = catalog();
        let validate = |id: &str, publisher: &str, source: &str| {
            catalog
                .validate_overlay(CommunityOverlay {
                    overlay_id: id.to_owned(),
                    publisher_id: publisher.to_owned(),
                    locale: "fr-CA".to_owned(),
                    app_release: "0.1.0".to_owned(),
                    format_version: FLUENT_FORMAT_VERSION.to_owned(),
                    source: source.to_owned(),
                })
                .unwrap()
        };
        let first = validate("first", "one", "empty-state = Premier\n");
        let second = validate(
            "second",
            "two",
            "empty-state = Second\ndone-label = Terminé\n",
        );
        let none = MessageArguments::new();
        for (overlays, message, text, id, publisher) in [
            ([&first, &second], "empty-state", "Premier", "first", "one"),
            ([&second, &first], "empty-state", "Second", "second", "two"),
            ([&first, &second], "done-label", "Terminé", "second", "two"),
        ] {
            let resolved =
                resolve_with_fallback(&catalog, "fr-CA", &overlays, message, &none).unwrap();
            assert_eq!(resolved.status, ResolutionStatus::CommunityOverlay);
            assert_eq!(resolved.text, text);
            assert_eq!(resolved.resolved_locale, "fr-CA");
            let MessageProvenance::Community {
                overlay_id,
                publisher_id,
                ..
            } = resolved.provenance
            else {
                panic!("overlay text must carry overlay provenance");
            };
            assert_eq!(overlay_id, id);
            assert_eq!(publisher_id, publisher);
        }
    }

    #[test]
    fn the_base_fallback_says_why() {
        // Oracle (#22934): en-GB reaches the packaged en through its chain
        // (PackagedBase); de has no overlay (UnsupportedLocaleFallback); an
        // unparsable tag falls back the same way rather than erroring; and
        // an overlay for an unrelated language is never used.
        let catalog = catalog();
        let french = admit_bundle(&catalog, &bundle(8, "fr", "empty-state = Aucun élément\n"))
            .unwrap()
            .overlay;
        let overlays = [&french];
        let none = MessageArguments::new();
        for (requested, status) in [
            ("en-GB", ResolutionStatus::PackagedBase),
            ("de", ResolutionStatus::UnsupportedLocaleFallback),
            ("not a tag!", ResolutionStatus::UnsupportedLocaleFallback),
        ] {
            let resolved =
                resolve_with_fallback(&catalog, requested, &overlays, "empty-state", &none)
                    .unwrap();
            assert_eq!(resolved.text, "No items yet", "{requested}");
            assert_eq!(resolved.resolved_locale, "en", "{requested}");
            assert_eq!(resolved.status, status, "{requested}");
            assert_eq!(resolved.requested_locale, requested);
        }
    }
}
