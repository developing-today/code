//! Release preflight: check that a world's active module is a signed
//! release before a client binds its join to it (#19253, #20452).
//!
//! A host with an active module admits only joins that name it. A
//! client learns the module from the host's `module_info` reply, so it
//! must not take the reply's hash on trust: [`verify_active_release`]
//! checks the provenance the host recorded for the module, by the same
//! rules the browser shell applies to `/api/world/current-release`:
//!
//! - the module came from a signed program bundle whose publisher the
//!   host's trust list verified;
//! - the bundle signature and the release proof signature verify under
//!   the manifest's author key, and the capability release declaration
//!   matches its inputs ([`BundleRecord::verify`]);
//! - the manifest, the program identity, the publisher and the host's
//!   active module hash all name the same module and the same author.
//!
//! The join then carries the module hash and the release identity (the
//! SHA-256 of the signed manifest), and the host rechecks both
//! atomically with admission, so a release that changes between the
//! query and the join refuses the join. A module that did not come from
//! a verified signed release is refused here; clients offer an explicit
//! module-hash option as the way to trust one.

use crate::program_bundle::{BundleRecord, release_manifest_identity};
use crate::world::{ModuleProvenance, TrustBasis};

/// A release the preflight verified: what a join names, and who
/// published it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VerifiedRelease {
    /// The active module hash the join names.
    pub module_hash: String,
    /// The release identity the join names: the SHA-256 of the signed
    /// manifest, lower-case hex.
    pub release_identity: String,
    /// The publisher's Ed25519 public key, lower-case hex.
    pub publisher: String,
}

impl VerifiedRelease {
    /// Whether this verified release matches both the `module_hash` and
    /// `release_identity` carried by a join request.
    #[must_use]
    pub fn matches_join(&self, module_hash: &str, release_identity: &str) -> bool {
        self.module_hash == module_hash && self.release_identity == release_identity
    }

    /// Whether this release was published by `publisher` (lower-case hex Ed25519 key).
    #[must_use]
    pub fn is_published_by(&self, publisher: &str) -> bool {
        self.publisher == publisher
    }
}

/// Why the active module has no verifiable signed release.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UnverifiedRelease(pub String);

impl UnverifiedRelease {
    /// The human-readable reason why the active module could not be verified.
    #[must_use]
    pub fn reason(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Display for UnverifiedRelease {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "release unavailable: {}", self.0)
    }
}

impl std::error::Error for UnverifiedRelease {}

/// Verify that `module_hash`, the host's active module, is the signed
/// release `provenance` records, and return the identity to join with.
///
/// # Errors
///
/// [`UnverifiedRelease`] when the module is not a signed release the
/// host's trust list verified, or any signature or identity check fails.
pub fn verify_active_release(
    module_hash: &str,
    provenance: Option<&ModuleProvenance>,
) -> Result<VerifiedRelease, UnverifiedRelease> {
    let unverified = |why: &str| UnverifiedRelease(why.to_owned());
    let Some(provenance) = provenance else {
        return Err(unverified("the active module has no recorded provenance"));
    };
    let ModuleProvenance::Bundle(bundle) = provenance else {
        return Err(unverified(
            "the active module is not a signed program bundle",
        ));
    };
    let trust = bundle
        .publisher_trust
        .as_ref()
        .ok_or_else(|| unverified("the host recorded no publisher trust decision"))?;
    if trust.basis != TrustBasis::SignatureVerified {
        return Err(unverified(
            "the publisher is not accepted by the host trust list",
        ));
    }
    let (Some(manifest), Some(release_proof_signature)) = (
        bundle.release_manifest.as_ref(),
        bundle.release_proof_signature.as_ref(),
    ) else {
        return Err(unverified("the signed release declaration is missing"));
    };
    let record = BundleRecord {
        manifest: manifest.clone(),
        bundle_signature: bundle.bundle_signature.clone(),
        release_proof_signature: Some(release_proof_signature.clone()),
    };
    let verified = record
        .verify()
        .map_err(|error| UnverifiedRelease(format!("the release does not verify: {error}")))?;
    let Some(declaration) = verified.capability_release.as_ref() else {
        return Err(unverified("the capability release declaration is missing"));
    };
    if verified.content_hash != module_hash
        || bundle.program.content_hash != module_hash
        || declaration.release_identity != module_hash
    {
        return Err(unverified(
            "the signed release names a different module than the host runs",
        ));
    }
    if bundle.program.author != verified.author
        || trust.publisher.as_deref() != Some(verified.author.as_str())
    {
        return Err(unverified(
            "the publisher does not match the signed release",
        ));
    }
    Ok(VerifiedRelease {
        module_hash: module_hash.to_owned(),
        release_identity: release_manifest_identity(manifest),
        publisher: verified.author,
    })
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use std::collections::BTreeSet;

    use ed25519_dalek::SigningKey;

    use super::{UnverifiedRelease, verify_active_release};
    use crate::program_bundle::{
        CapabilityReleaseInputs, ProgramBundle, ProgramSpec, export,
        export_with_capability_release, release_manifest_identity,
    };
    use crate::world::{BundleProvenance, ModuleProvenance, TrustBasis, TrustDecision};

    const PAYLOAD: &[u8] = b"\0asm\x01\0\0\0 release preflight payload";

    fn author() -> SigningKey {
        SigningKey::from_bytes(&[7; 32])
    }

    fn spec() -> ProgramSpec<'static> {
        ProgramSpec {
            name: "counter",
            version: 1,
            licence: None,
            description: None,
            categories: &[],
            http_fetch_sources: &[],
            level: None,
        }
    }

    fn signed() -> ProgramBundle {
        export_with_capability_release(
            PAYLOAD.to_vec(),
            spec(),
            CapabilityReleaseInputs {
                requested: BTreeSet::from(["chat.say".to_owned()]),
                optional: BTreeSet::new(),
            },
            &author(),
        )
        .unwrap()
    }

    /// The provenance a host with `bundle`'s author on its trust list
    /// records for an install of it.
    fn trusted(bundle: &ProgramBundle) -> BundleProvenance {
        let mut provenance = bundle.provenance();
        provenance.publisher_trust = Some(TrustDecision {
            basis: TrustBasis::SignatureVerified,
            publisher: Some(provenance.program.author.clone()),
        });
        provenance
    }

    fn why(hash: &str, provenance: &BundleProvenance) -> String {
        match verify_active_release(hash, Some(&ModuleProvenance::Bundle(provenance.clone()))) {
            Err(UnverifiedRelease(why)) => why,
            Ok(release) => panic!("expected a refusal, verified {release:?}"),
        }
    }

    #[test]
    fn a_trusted_signed_release_yields_the_join_identity() {
        let bundle = signed();
        let provenance = trusted(&bundle);
        let hash = provenance.program.content_hash.clone();
        let release =
            verify_active_release(&hash, Some(&ModuleProvenance::Bundle(provenance.clone())))
                .unwrap();
        assert_eq!(release.module_hash, hash);
        assert_eq!(
            release.release_identity,
            release_manifest_identity(provenance.release_manifest.as_deref().unwrap())
        );
        assert_eq!(release.publisher, provenance.program.author);
    }

    #[test]
    fn a_module_without_a_bundle_release_is_refused() {
        let none = verify_active_release("ab", None).unwrap_err();
        assert!(none.0.contains("no recorded provenance"), "{none}");
        let raw = verify_active_release("ab", Some(&ModuleProvenance::Artifact)).unwrap_err();
        assert!(raw.0.contains("not a signed program bundle"), "{raw}");
        assert_eq!(raw.to_string(), format!("release unavailable: {}", raw.0));
    }

    #[test]
    fn a_publisher_the_trust_list_did_not_verify_is_refused() {
        let mut provenance = trusted(&signed());
        let hash = provenance.program.content_hash.clone();
        provenance.publisher_trust = None;
        assert!(why(&hash, &provenance).contains("no publisher trust decision"));
        for basis in [TrustBasis::NoTrustList, TrustBasis::ServerCompiled] {
            provenance.publisher_trust = Some(TrustDecision {
                basis,
                publisher: Some(provenance.program.author.clone()),
            });
            assert!(why(&hash, &provenance).contains("trust list"), "{basis:?}");
        }
    }

    #[test]
    fn a_bundle_without_a_release_declaration_is_refused() {
        let unsigned = export(PAYLOAD.to_vec(), spec(), &author()).unwrap();
        let provenance = trusted(&unsigned);
        let hash = provenance.program.content_hash.clone();
        assert!(why(&hash, &provenance).contains("declaration is missing"));
    }

    #[test]
    fn edits_to_the_recorded_release_are_refused() {
        let provenance = trusted(&signed());
        let hash = provenance.program.content_hash.clone();

        let mut forged = provenance.clone();
        forged.release_manifest = Some(
            forged
                .release_manifest
                .unwrap()
                .replace("\"counter\"", "\"counted\""),
        );
        assert!(why(&hash, &forged).starts_with("the release does not verify"));

        let mut proof = provenance.clone();
        proof.release_proof_signature = Some("00".repeat(64));
        assert!(why(&hash, &proof).starts_with("the release does not verify"));

        assert!(why(&"cd".repeat(32), &provenance).contains("different module"));

        let mut program = provenance.clone();
        program.program.content_hash = "cd".repeat(32);
        assert!(why(&hash, &program).contains("different module"));

        let mut publisher = provenance;
        publisher.publisher_trust = Some(TrustDecision {
            basis: TrustBasis::SignatureVerified,
            publisher: Some("ef".repeat(32)),
        });
        assert!(why(&hash, &publisher).contains("publisher does not match"));
    }

    #[test]
    fn verified_and_unverified_release_helpers_check_bindings_and_reason() {
        let bundle = signed();
        let provenance = trusted(&bundle);
        let hash = provenance.program.content_hash.clone();
        let release =
            verify_active_release(&hash, Some(&ModuleProvenance::Bundle(provenance.clone())))
                .unwrap();

        assert!(release.matches_join(&release.module_hash, &release.release_identity));
        assert!(!release.matches_join("other-hash", &release.release_identity));
        assert!(!release.matches_join(&release.module_hash, "other-identity"));
        assert!(release.is_published_by(&provenance.program.author));
        assert!(!release.is_published_by("other-publisher"));

        let err = verify_active_release("ab", None).unwrap_err();
        assert_eq!(err.reason(), "the active module has no recorded provenance");
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod proptest_invariants {
    use std::collections::BTreeSet;

    use ed25519_dalek::SigningKey;
    use proptest::prelude::*;

    use super::{UnverifiedRelease, verify_active_release};
    use crate::program_bundle::{
        CapabilityReleaseInputs, ProgramSpec, export, export_with_capability_release,
        release_manifest_identity,
    };
    use crate::world::{ModuleProvenance, TrustBasis, TrustDecision};

    fn make_spec(name: &str, version: u64) -> ProgramSpec<'_> {
        ProgramSpec {
            name,
            version,
            licence: None,
            description: None,
            categories: &[],
            http_fetch_sources: &[],
            level: None,
        }
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(32))]

        #[test]
        fn trusted_signed_release_verifies_for_arbitrary_payload_keys_and_metadata(
            payload in proptest::collection::vec(any::<u8>(), 1..=128),
            key_seed in any::<[u8; 32]>(),
            name in "[a-z][a-z0-9_-]{0,15}",
            version in 1u64..=1000,
            requested in proptest::collection::btree_set("[a-z]{2,8}\\.[a-z]{2,8}", 0..=3),
            optional in proptest::collection::btree_set("[a-z]{2,8}\\.[a-z]{2,8}", 0..=3),
        ) {
            let signing_key = SigningKey::from_bytes(&key_seed);
            let bundle = export_with_capability_release(
                payload,
                make_spec(&name, version),
                CapabilityReleaseInputs {
                    requested,
                    optional,
                },
                &signing_key,
            )
            .expect("valid program spec exports signed capability release");

            let mut provenance = bundle.provenance();
            provenance.publisher_trust = Some(TrustDecision {
                basis: TrustBasis::SignatureVerified,
                publisher: Some(provenance.program.author.clone()),
            });

            let hash = provenance.program.content_hash.clone();
            let verified = verify_active_release(
                &hash,
                Some(&ModuleProvenance::Bundle(provenance.clone())),
            )
            .expect("trusted signed release must pass preflight");

            prop_assert_eq!(verified.module_hash, hash);
            prop_assert_eq!(
                verified.release_identity,
                release_manifest_identity(
                    provenance
                        .release_manifest
                        .as_deref()
                        .expect("capability release bundle carries manifest")
                )
            );
            prop_assert_eq!(verified.publisher, provenance.program.author);
        }

        #[test]
        fn mismatched_hash_trust_or_provenance_is_always_refused_with_formatted_display(
            payload in proptest::collection::vec(any::<u8>(), 1..=64),
            key_seed in any::<[u8; 32]>(),
            other_key_seed in any::<[u8; 32]>(),
            alt_hash in "[0-9a-f]{64}",
            untrusted_basis in prop_oneof![
                Just(TrustBasis::NoTrustList),
                Just(TrustBasis::ServerCompiled),
            ],
        ) {
            let signing_key = SigningKey::from_bytes(&key_seed);
            let bundle = export_with_capability_release(
                payload,
                make_spec("proptest-mod", 1),
                CapabilityReleaseInputs {
                    requested: BTreeSet::new(),
                    optional: BTreeSet::new(),
                },
                &signing_key,
            )
            .expect("capability release export succeeds");

            let mut trusted_prov = bundle.provenance();
            trusted_prov.publisher_trust = Some(TrustDecision {
                basis: TrustBasis::SignatureVerified,
                publisher: Some(trusted_prov.program.author.clone()),
            });
            let active_hash = trusted_prov.program.content_hash.clone();

            // Missing provenance and raw artifact provenance are always refused.
            let missing_err = verify_active_release(&active_hash, None)
                .expect_err("None provenance must fail");
            prop_assert_eq!(
                missing_err.to_string(),
                format!("release unavailable: {}", missing_err.0)
            );
            let artifact_err =
                verify_active_release(&active_hash, Some(&ModuleProvenance::Artifact))
                    .expect_err("Artifact provenance must fail");
            prop_assert_eq!(
                artifact_err.to_string(),
                format!("release unavailable: {}", artifact_err.0)
            );

            // Untrusted basis is refused.
            let mut bad_basis = trusted_prov.clone();
            bad_basis.publisher_trust = Some(TrustDecision {
                basis: untrusted_basis,
                publisher: Some(bad_basis.program.author.clone()),
            });
            let basis_err: UnverifiedRelease = verify_active_release(
                &active_hash,
                Some(&ModuleProvenance::Bundle(bad_basis)),
            )
            .expect_err("non-SignatureVerified trust basis must fail");
            prop_assert!(basis_err.0.contains("trust list"));

            // Distinct active module hash is refused.
            if alt_hash != active_hash {
                let hash_err = verify_active_release(
                    &alt_hash,
                    Some(&ModuleProvenance::Bundle(trusted_prov.clone())),
                )
                .expect_err("different active module hash must fail");
                prop_assert!(hash_err.0.contains("different module"));
            }

            // Different trusted publisher key is refused.
            let other_author = SigningKey::from_bytes(&other_key_seed)
                .verifying_key()
                .to_bytes()
                .iter()
                .map(|b| format!("{b:02x}"))
                .collect::<String>();
            if other_author != trusted_prov.program.author {
                let mut wrong_pub = trusted_prov;
                wrong_pub.publisher_trust = Some(TrustDecision {
                    basis: TrustBasis::SignatureVerified,
                    publisher: Some(other_author),
                });
                let pub_err = verify_active_release(
                    &active_hash,
                    Some(&ModuleProvenance::Bundle(wrong_pub)),
                )
                .expect_err("mismatched trusted publisher must fail");
                prop_assert!(pub_err.0.contains("publisher does not match"));
            }
        }

        #[test]
        fn bundle_without_capability_release_is_always_refused(
            payload in proptest::collection::vec(any::<u8>(), 1..=64),
            key_seed in any::<[u8; 32]>(),
            version in 1u64..=100,
        ) {
            let signing_key = SigningKey::from_bytes(&key_seed);
            let bundle = export(payload, make_spec("unsigned-release", version), &signing_key)
                .expect("plain bundle export succeeds");
            let mut provenance = bundle.provenance();
            provenance.publisher_trust = Some(TrustDecision {
                basis: TrustBasis::SignatureVerified,
                publisher: Some(provenance.program.author.clone()),
            });
            let hash = provenance.program.content_hash.clone();
            let err = verify_active_release(&hash, Some(&ModuleProvenance::Bundle(provenance)))
                .expect_err("plain bundle without capability release must fail");
            prop_assert!(err.0.contains("declaration is missing"));
        }
    }
}
