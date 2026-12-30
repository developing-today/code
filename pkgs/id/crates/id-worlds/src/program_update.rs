//! Program update discovery and the update envelope decision (#8546,
//! first slice; design of record
//! `doc/2026-11-11T05-24-00Z_design_id_program_ecosystem_v2/` §§4–5, §8).
//!
//! An installed program bundle follows its author's version line: the
//! (author key, name) pair of its D1 identity. This module answers the
//! questions the update flow asks before anything is applied:
//!
//! - [`discover`]: which offered records are verified, newer releases of
//!   the installed line. Discovery reads; it never changes an install, so
//!   a pinned install is only ever reported on.
//! - [`decide_update`]: whether a verified candidate may apply without the
//!   owner's approval. Only a `tracking` install, offered a candidate that
//!   keeps the ABI descriptor, widens no required capability and whose
//!   state migration passed its F12.9 probe, applies without approval.
//!   Every other candidate is `update_approval_required`, carrying the one
//!   fixed summary the owner approves from.
//! - [`updated_install_record`]: the install record after an applied
//!   update. It names the new D1 identity and keeps the owner's policy.
//!
//! Verification comes first and policy second: both entry points take a
//! manifest that already verified ([`BundleRecord::verify`] or
//! [`crate::program_bundle::ProgramBundle::decode`]), so policy is never
//! consulted for an unverified bundle. The decision depends only on the
//! verified manifest, so a candidate fetched from a registry and the same
//! bundle read from a local file get the same answer.
//!
//! The apply act is `WorldService::update_bundle` (and
//! `WorldService::update_bundle_as` for account-attributed sessions): it
//! decides on the verified candidate, re-checks the account's F12.10
//! storage quota at apply time (releasing the charge if install or state
//! migration fails), then installs it carrying the running program's state,
//! which is where the migration probe runs (the world refuses the act, and
//! keeps the running program, when the state does not carry). Signed author
//! changelogs carried on [`BundleManifest::changelog`] surface verbatim in
//! [`UpdateSummary::changelog`], falling back to [`NO_CHANGELOG`] when
//! absent. The per-install update history is read from the journal
//! ([`crate::world_store::bundle_install_history`]). The capabilities
//! compared are the declared `http.fetch` sources
//! ([`http_fetch_capabilities`]).

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

use crate::program_bundle::{
    AbiDescriptor, BundleError, BundleManifest, BundleRecord, ProgramBundle, ProgramIdentity,
};
use crate::world::{BundleProvenance, InstallPolicy};

/// What an update summary shows when the author provided no changelog.
/// It is never filled in from anything else (design v2 §6).
pub const NO_CHANGELOG: &str = "no changelog provided by the author";

/// Why an offered bundle is not an update to an install at all.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum UpdateRefusal {
    /// `update_wrong_line`: the bundle belongs to another (author, name)
    /// line. A fork is a different line. It may still be installed as a new
    /// program on a fresh decision, but never as an update.
    #[error(
        "update_wrong_line: {offered_author}/{offered_name} is not the installed line {installed_author}/{installed_name}"
    )]
    WrongLine {
        /// The installed program's author key.
        installed_author: String,
        /// The installed program's name.
        installed_name: String,
        /// The offered bundle's author key.
        offered_author: String,
        /// The offered bundle's name.
        offered_name: String,
    },
    /// The bundle is on the installed line but is not a later release.
    #[error("version {offered} is not newer than the installed version {installed}")]
    NotNewer {
        /// The installed version.
        installed: u64,
        /// The offered version.
        offered: u64,
    },
}

/// One way a candidate falls outside the update envelope (design D4, v2 §5
/// step 2). Each names the envelope term it breaches.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "term", content = "detail")]
pub enum EnvelopeBreach {
    /// The candidate targets a different guest ABI.
    #[serde(rename = "abi_change")]
    AbiChanged {
        /// The installed ABI.
        from: AbiDescriptor,
        /// The candidate's ABI.
        to: AbiDescriptor,
    },
    /// The candidate requires capabilities the installed version does not.
    #[serde(rename = "capability_widening")]
    CapabilitiesWidened {
        /// The capabilities added, in name order.
        added: BTreeSet<String>,
    },
    /// The state migration probe failed, so applying would roll back.
    #[serde(rename = "migration_failure")]
    MigrationFailed {
        /// The probe's failure, as reported.
        reason: String,
    },
}

impl EnvelopeBreach {
    /// The envelope term this breach names.
    #[must_use]
    pub const fn term(&self) -> &'static str {
        match self {
            Self::AbiChanged { .. } => "abi_change",
            Self::CapabilitiesWidened { .. } => "capability_widening",
            Self::MigrationFailed { .. } => "migration_failure",
        }
    }
}

/// The outcome of the F12.9 migration probe run on a copy of the running
/// program, before any decision.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MigrationProbe {
    /// The migrated state round-tripped; the upgrade would commit.
    Passed,
    /// The probe failed; applying would roll back.
    Failed(String),
}

/// The required capabilities of the installed version and the candidate,
/// as the host knows them. Bundles do not state capabilities yet.
#[derive(Clone, Copy, Debug)]
pub struct RequiredCapabilities<'a> {
    /// What the installed version requires.
    pub installed: &'a BTreeSet<String>,
    /// What the candidate requires.
    pub candidate: &'a BTreeSet<String>,
}

/// The one fixed summary an update is decided on (v2 §5 step 3).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UpdateSummary {
    /// The installed identity.
    pub from: ProgramIdentity,
    /// The candidate identity.
    pub to: ProgramIdentity,
    /// The author's changelog for the candidate, or [`NO_CHANGELOG`].
    pub changelog: String,
    /// The install's policy, which an applied update keeps.
    pub policy: InstallPolicy,
    /// Every envelope term the candidate breaches; empty inside it.
    pub breaches: Vec<EnvelopeBreach>,
}

/// Whether a candidate applies without the owner's approval.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UpdateDecision {
    /// A tracking install and an in-envelope candidate: the update may
    /// apply without an approval act.
    Applies(UpdateSummary),
    /// `update_approval_required`: a pinned install, or a candidate outside
    /// the envelope. This is a state, not a failure; nothing applies until
    /// the owner approves this summary.
    ApprovalRequired(UpdateSummary),
}

impl UpdateDecision {
    /// The summary the decision was made on.
    #[must_use]
    pub const fn summary(&self) -> &UpdateSummary {
        match self {
            Self::Applies(summary) | Self::ApprovalRequired(summary) => summary,
        }
    }
}

/// Whether a verified candidate is a later release on the installed line.
///
/// # Errors
///
/// [`UpdateRefusal::WrongLine`] for another (author, name) line, and
/// [`UpdateRefusal::NotNewer`] for the same or an earlier version.
pub fn check_line(
    installed: &BundleProvenance,
    candidate: &BundleManifest,
) -> Result<(), UpdateRefusal> {
    let offered = candidate.identity();
    if !installed.program.same_channel(&offered) {
        return Err(UpdateRefusal::WrongLine {
            installed_author: installed.program.author.clone(),
            installed_name: installed.program.name.clone(),
            offered_author: offered.author,
            offered_name: offered.name,
        });
    }
    if offered.version <= installed.program.version {
        return Err(UpdateRefusal::NotNewer {
            installed: installed.program.version,
            offered: offered.version,
        });
    }
    Ok(())
}

/// Decide whether a verified candidate may apply to `installed` without the
/// owner's approval (v2 §5 step 2).
///
/// # Errors
///
/// [`UpdateRefusal`] when the candidate is not an update to this install.
pub fn decide_update(
    installed: &BundleProvenance,
    candidate: &BundleManifest,
    capabilities: RequiredCapabilities<'_>,
    migration: &MigrationProbe,
) -> Result<UpdateDecision, UpdateRefusal> {
    check_line(installed, candidate)?;
    let mut breaches = Vec::new();
    if candidate.abi != installed.abi {
        breaches.push(EnvelopeBreach::AbiChanged {
            from: installed.abi.clone(),
            to: candidate.abi.clone(),
        });
    }
    let added: BTreeSet<String> = capabilities
        .candidate
        .difference(capabilities.installed)
        .cloned()
        .collect();
    if !added.is_empty() {
        breaches.push(EnvelopeBreach::CapabilitiesWidened { added });
    }
    if let MigrationProbe::Failed(reason) = migration {
        breaches.push(EnvelopeBreach::MigrationFailed {
            reason: reason.clone(),
        });
    }
    let changelog = candidate
        .changelog
        .as_deref()
        .filter(|text| !text.trim().is_empty())
        .unwrap_or(NO_CHANGELOG)
        .to_owned();
    let summary = UpdateSummary {
        from: installed.program.clone(),
        to: candidate.identity(),
        changelog,
        policy: installed.policy,
        breaches,
    };
    if installed.policy == InstallPolicy::Tracking && summary.breaches.is_empty() {
        Ok(UpdateDecision::Applies(summary))
    } else {
        Ok(UpdateDecision::ApprovalRequired(summary))
    }
}

/// What a discovery check found among the offered records.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Discovery {
    /// Verified later releases of the installed line, oldest first, each
    /// identity once.
    pub candidates: Vec<ProgramIdentity>,
    /// Records that failed verification, by their position in the offer,
    /// with the failing check. Policy was never consulted for them.
    pub unverified: Vec<(usize, BundleError)>,
}

/// Check offered records for later releases of the installed line (v2 §4).
///
/// Every record is verified first. Records on other lines, and releases
/// that are not newer, are not candidates. Discovery is the same for both
/// policies and changes nothing: whether a candidate may apply is
/// [`decide_update`]'s question.
#[must_use]
pub fn discover<'a>(
    installed: &BundleProvenance,
    offered: impl IntoIterator<Item = &'a BundleRecord>,
) -> Discovery {
    let mut discovery = Discovery::default();
    for (position, record) in offered.into_iter().enumerate() {
        match record.verify() {
            Ok(manifest) => {
                let identity = manifest.identity();
                if check_line(installed, &manifest).is_ok()
                    && !discovery.candidates.contains(&identity)
                {
                    discovery.candidates.push(identity);
                }
            }
            Err(error) => discovery.unverified.push((position, error)),
        }
    }
    discovery.candidates.sort_by(|a, b| {
        a.version
            .cmp(&b.version)
            .then_with(|| a.content_hash.cmp(&b.content_hash))
    });
    discovery
}

/// What an update act did with a verified candidate (#8546).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BundleUpdate {
    /// The update applied: the candidate runs with the running program's
    /// state carried into it, and the install record names the candidate
    /// with the owner's policy kept.
    Applied {
        /// The candidate payload's module hash, now active.
        module_hash: String,
        /// The journal sequence of the update's install event.
        sequence: u64,
        /// The summary the update applied on.
        summary: UpdateSummary,
    },
    /// `update_approval_required`: nothing changed. The update applies only
    /// when the owner approves this summary.
    ApprovalRequired(UpdateSummary),
}

/// Why an update act changed nothing (#8546). Every refusal leaves the
/// running program, its state and its install record as they were.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum BundleUpdateError {
    /// The candidate bundle failed verification; the error names the check.
    #[error(transparent)]
    Bundle(BundleError),
    /// The active program did not come from a program bundle, so it has no
    /// version line to update.
    #[error("the active program is not a bundle install, so it has no update line")]
    NotABundleInstall,
    /// The candidate is not an update to the active install.
    #[error(transparent)]
    Refused(UpdateRefusal),
    /// `update_rolled_back`: the running state did not carry into the
    /// candidate. The summary names the `migration_failure` breach.
    #[error("update_rolled_back: the running state did not carry into the update")]
    RolledBack(UpdateSummary),
    /// `update_quota_exceeded`: applying the update would exceed the
    /// account's F12.10 storage quota (#1067, #8546). Nothing changed.
    #[error("update_quota_exceeded (storage): {0}")]
    QuotaExceeded(crate::account_charge::AccountStorageRefusal),
    /// The candidate bundle matches an active tombstone and cannot be applied.
    #[error(transparent)]
    Tombstoned(crate::program_gallery_admission::TombstoneError),
    /// The world refused the verified candidate exactly as it would refuse
    /// the same signed install.
    #[error("the verified update was not installed: {0:?}")]
    Install(crate::world_session::InstallError),
}

/// The capabilities a declared `http.fetch` source set requires, one name
/// per source (`http.fetch:<entry>`), for the envelope's capability
/// comparison. No declaration requires none.
#[must_use]
pub fn http_fetch_capabilities(
    sources: Option<&[crate::world_caps::HttpFetchSource]>,
) -> BTreeSet<String> {
    sources
        .unwrap_or_default()
        .iter()
        .map(|source| format!("http.fetch:{}", source.entry))
        .collect()
}

/// The install record after `candidate` is applied over `installed`: the
/// candidate's identity, ABI, lineage, licence and signature, with the
/// owner's policy kept (v2 §5 step 4).
#[must_use]
pub fn updated_install_record(
    installed: &BundleProvenance,
    candidate: &ProgramBundle,
) -> BundleProvenance {
    BundleProvenance {
        policy: installed.policy,
        ..candidate.provenance()
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;
    use crate::program_bundle::{ProgramSpec, export, fork};
    use ed25519_dalek::SigningKey;

    const PAYLOAD: &[u8] = b"\0asm\x01\0\0\0 program payload";

    fn alice() -> SigningKey {
        SigningKey::from_bytes(&[1; 32])
    }

    fn bob() -> SigningKey {
        SigningKey::from_bytes(&[2; 32])
    }

    fn release(name: &str, version: u64, author: &SigningKey) -> ProgramBundle {
        let mut payload = PAYLOAD.to_vec();
        payload.extend_from_slice(&version.to_le_bytes());
        export(
            payload,
            ProgramSpec {
                name,
                version,
                licence: Some("MIT"),
                description: None,
                categories: &[],
                http_fetch_sources: &[],
                level: None,
            },
            author,
        )
        .unwrap()
    }

    fn installed(policy: InstallPolicy) -> BundleProvenance {
        let mut record = release("chess", 3, &alice()).provenance();
        record.policy = policy;
        record
    }

    fn none() -> BTreeSet<String> {
        BTreeSet::new()
    }

    fn decide(
        install: &BundleProvenance,
        candidate: &ProgramBundle,
        caps: (&BTreeSet<String>, &BTreeSet<String>),
        migration: &MigrationProbe,
    ) -> Result<UpdateDecision, UpdateRefusal> {
        decide_update(
            install,
            candidate.manifest(),
            RequiredCapabilities {
                installed: caps.0,
                candidate: caps.1,
            },
            migration,
        )
    }

    #[test]
    fn an_in_envelope_update_applies_under_tracking_and_keeps_the_policy() {
        let install = installed(InstallPolicy::Tracking);
        let next = release("chess", 4, &alice());
        let decision =
            decide(&install, &next, (&none(), &none()), &MigrationProbe::Passed).unwrap();
        let summary = match decision {
            UpdateDecision::Applies(summary) => summary,
            other @ UpdateDecision::ApprovalRequired(_) => {
                panic!("expected Applies, got {other:?}")
            }
        };
        assert_eq!(summary.from, install.program);
        assert_eq!(summary.to, next.identity());
        assert_eq!(summary.changelog, NO_CHANGELOG);
        assert!(summary.breaches.is_empty());

        let after = updated_install_record(&install, &next);
        assert_eq!(after.program, next.identity());
        assert_eq!(after.policy, InstallPolicy::Tracking);
        assert_eq!(after.bundle_signature, next.bundle_signature());
    }

    #[test]
    fn a_pinned_install_needs_approval_even_inside_the_envelope() {
        let install = installed(InstallPolicy::Pinned);
        let next = release("chess", 4, &alice());
        let decision =
            decide(&install, &next, (&none(), &none()), &MigrationProbe::Passed).unwrap();
        let summary = match decision {
            UpdateDecision::ApprovalRequired(summary) => summary,
            other @ UpdateDecision::Applies(_) => {
                panic!("expected ApprovalRequired, got {other:?}")
            }
        };
        assert!(summary.breaches.is_empty());
        assert_eq!(summary.policy, InstallPolicy::Pinned);
        assert_eq!(
            updated_install_record(&install, &next).policy,
            InstallPolicy::Pinned
        );
    }

    #[test]
    fn each_out_of_envelope_variant_requires_approval_and_names_its_term() {
        let install = installed(InstallPolicy::Tracking);
        let next = release("chess", 4, &alice());

        let mut older_abi = install.clone();
        older_abi.abi = AbiDescriptor {
            family: "plaza".to_owned(),
            version: 0,
        };
        let storage = BTreeSet::from(["storage".to_owned()]);
        let empty = none();
        let cases = [
            (
                older_abi,
                (&empty, &empty),
                MigrationProbe::Passed,
                "abi_change",
            ),
            (
                install.clone(),
                (&empty, &storage),
                MigrationProbe::Passed,
                "capability_widening",
            ),
            (
                install.clone(),
                (&empty, &empty),
                MigrationProbe::Failed("guest migrate export failed".to_owned()),
                "migration_failure",
            ),
        ];
        for (install, caps, migration, term) in cases {
            let decision = decide(&install, &next, caps, &migration).unwrap();
            let summary = match decision {
                UpdateDecision::ApprovalRequired(summary) => summary,
                other @ UpdateDecision::Applies(_) => {
                    panic!("{term}: expected ApprovalRequired, got {other:?}")
                }
            };
            let terms: Vec<_> = summary.breaches.iter().map(EnvelopeBreach::term).collect();
            assert_eq!(terms, [term]);
        }

        // Narrowing capabilities is not a widening.
        let decision = decide(
            &install,
            &next,
            (&storage, &none()),
            &MigrationProbe::Passed,
        )
        .unwrap();
        assert!(matches!(decision, UpdateDecision::Applies(_)));
    }

    #[test]
    fn a_fork_or_another_name_is_the_wrong_line_and_never_an_update() {
        let install = installed(InstallPolicy::Tracking);
        let parent = release("chess", 3, &alice());
        let forked = fork(
            &parent,
            PAYLOAD.to_vec(),
            ProgramSpec {
                name: "chess",
                version: 9,
                licence: None,
                description: None,
                categories: &[],
                http_fetch_sources: &[],
                level: None,
            },
            &bob(),
        )
        .unwrap();
        let renamed = release("checkers", 9, &alice());
        for candidate in [&forked, &renamed] {
            assert!(matches!(
                decide(
                    &install,
                    candidate,
                    (&none(), &none()),
                    &MigrationProbe::Passed
                ),
                Err(UpdateRefusal::WrongLine { .. })
            ));
        }
        let same = release("chess", 3, &alice());
        let older = release("chess", 2, &alice());
        for candidate in [&same, &older] {
            assert!(matches!(
                decide(
                    &install,
                    candidate,
                    (&none(), &none()),
                    &MigrationProbe::Passed
                ),
                Err(UpdateRefusal::NotNewer { installed: 3, .. })
            ));
        }
    }

    #[test]
    fn discovery_reports_only_verified_newer_releases_of_the_line() {
        let install = installed(InstallPolicy::Pinned);
        let before = install.clone();
        let v5 = release("chess", 5, &alice()).record();
        let v4 = release("chess", 4, &alice()).record();
        let mut tampered = release("chess", 6, &alice()).record();
        tampered.manifest = tampered.manifest.replace("\"chess\"", "\"chesz\"");
        let offered = [
            v5.clone(),
            release("chess", 3, &alice()).record(),
            release("checkers", 7, &alice()).record(),
            tampered,
            v4.clone(),
            v5.clone(),
        ];
        let discovery = discover(&install, &offered);
        let versions: Vec<_> = discovery.candidates.iter().map(|c| c.version).collect();
        assert_eq!(versions, [4, 5]);
        assert_eq!(discovery.unverified.len(), 1);
        assert_eq!(discovery.unverified[0].0, 3);
        // Discovery reads only: the pinned install is unchanged.
        assert_eq!(install, before);
    }

    #[test]
    fn a_registry_record_and_the_local_file_get_the_same_decision() {
        let install = installed(InstallPolicy::Tracking);
        let next = release("chess", 4, &alice());
        let from_file = ProgramBundle::decode(&next.to_bytes()).unwrap();
        let from_registry = next.record().verify().unwrap();
        let empty = none();
        let caps = RequiredCapabilities {
            installed: &empty,
            candidate: &empty,
        };
        let file_decision = decide_update(
            &install,
            from_file.manifest(),
            caps,
            &MigrationProbe::Passed,
        )
        .unwrap();
        let registry_decision =
            decide_update(&install, &from_registry, caps, &MigrationProbe::Passed).unwrap();
        assert_eq!(file_decision, registry_decision);
    }

    #[test]
    fn signed_changelog_surfaces_verbatim_and_falls_back_to_no_changelog() {
        use crate::program_bundle::export_with_changelog;

        let install = installed(InstallPolicy::Tracking);
        let notes = "Add en passant support; no state schema changes.";
        let with_notes = export_with_changelog(
            b"v4 payload".to_vec(),
            ProgramSpec {
                name: "chess",
                version: 4,
                licence: Some("MIT"),
                description: None,
                categories: &[],
                http_fetch_sources: &[],
                level: None,
            },
            Some(notes),
            &alice(),
        )
        .unwrap();
        let decision = decide(
            &install,
            &with_notes,
            (&none(), &none()),
            &MigrationProbe::Passed,
        )
        .unwrap();
        assert_eq!(decision.summary().changelog, notes);

        let without_notes = release("chess", 4, &alice());
        let fallback = decide(
            &install,
            &without_notes,
            (&none(), &none()),
            &MigrationProbe::Passed,
        )
        .unwrap();
        assert_eq!(fallback.summary().changelog, NO_CHANGELOG);
    }

    #[test]
    fn update_summary_and_envelope_breach_serialize_with_canonical_terms() {
        let from = release("chess", 1, &alice()).identity();
        let to = release("chess", 2, &alice()).identity();
        let summary = UpdateSummary {
            from,
            to,
            changelog: "Release v2 notes".to_owned(),
            policy: InstallPolicy::Tracking,
            breaches: vec![
                EnvelopeBreach::AbiChanged {
                    from: AbiDescriptor::plaza_v1(),
                    to: AbiDescriptor {
                        family: "plaza".to_owned(),
                        version: 2,
                    },
                },
                EnvelopeBreach::CapabilitiesWidened {
                    added: BTreeSet::from(["http.fetch:example.com".to_owned()]),
                },
                EnvelopeBreach::MigrationFailed {
                    reason: "state did not round-trip".to_owned(),
                },
            ],
        };
        let value = serde_json::to_value(&summary).unwrap();
        assert_eq!(value["changelog"], "Release v2 notes");
        assert_eq!(value["policy"], "tracking");
        let breaches = value["breaches"].as_array().unwrap();
        assert_eq!(breaches.len(), 3);
        assert_eq!(breaches[0]["term"], "abi_change");
        assert_eq!(breaches[1]["term"], "capability_widening");
        assert_eq!(
            breaches[1]["detail"]["added"],
            serde_json::json!(["http.fetch:example.com"])
        );
        assert_eq!(breaches[2]["term"], "migration_failure");
        assert_eq!(breaches[2]["detail"]["reason"], "state did not round-trip");

        let round_trip: UpdateSummary = serde_json::from_value(value).unwrap();
        assert_eq!(round_trip, summary);

        let pinned_summary = UpdateSummary {
            policy: InstallPolicy::Pinned,
            breaches: Vec::new(),
            ..summary
        };
        let pinned_json = serde_json::to_value(&pinned_summary).unwrap();
        assert_eq!(pinned_json["policy"], "pinned");
        assert_eq!(
            serde_json::from_value::<UpdateSummary>(pinned_json).unwrap(),
            pinned_summary
        );
    }

    #[test]
    fn update_summary_rejects_unknown_fields() {
        let summary = UpdateSummary {
            from: release("chess", 1, &alice()).identity(),
            to: release("chess", 2, &alice()).identity(),
            changelog: "Release v2 notes".to_owned(),
            policy: InstallPolicy::Tracking,
            breaches: Vec::new(),
        };
        let mut val = serde_json::to_value(&summary).expect("serialize summary");
        val.as_object_mut()
            .expect("summary object")
            .insert("smuggled".to_owned(), serde_json::json!(true));
        assert!(serde_json::from_value::<UpdateSummary>(val).is_err());
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod proptests {
    use std::collections::BTreeSet;

    use ed25519_dalek::SigningKey;
    use proptest::prelude::*;

    use crate::program_bundle::{AbiDescriptor, ProgramSpec, export_with_changelog};
    use crate::world_caps::HttpFetchSource;

    use super::*;

    fn key(byte: u8) -> SigningKey {
        SigningKey::from_bytes(&[byte; 32])
    }

    fn build_bundle(
        name: &str,
        version: u64,
        changelog: Option<&str>,
        author: &SigningKey,
    ) -> ProgramBundle {
        let mut payload = b"\0asm\x01\0\0\0".to_vec();
        payload.extend_from_slice(&version.to_le_bytes());
        payload.extend_from_slice(name.as_bytes());
        export_with_changelog(
            payload,
            ProgramSpec {
                name,
                version,
                licence: Some("MIT"),
                description: None,
                categories: &[],
                http_fetch_sources: &[],
                level: None,
            },
            changelog,
            author,
        )
        .unwrap()
    }

    proptest! {
        #[test]
        fn prop_check_line_refusals_and_acceptance(
            same_author in any::<bool>(),
            same_name in any::<bool>(),
            installed_ver in 1_u64..=100,
            offered_ver in 1_u64..=100,
        ) {
            let author_a = key(11);
            let author_b = key(22);
            let installed = build_bundle("chess", installed_ver, None, &author_a).provenance();
            let offered_author = if same_author { &author_a } else { &author_b };
            let offered_name = if same_name { "chess" } else { "checkers" };
            let candidate = build_bundle(offered_name, offered_ver, None, offered_author);

            let res = check_line(&installed, candidate.manifest());
            if !same_author || !same_name {
                prop_assert!(matches!(res, Err(UpdateRefusal::WrongLine { .. })), "expected wrong-line refusal");
            } else if offered_ver <= installed_ver {
                prop_assert_eq!(
                    res,
                    Err(UpdateRefusal::NotNewer {
                        installed: installed_ver,
                        offered: offered_ver,
                    })
                );
            } else {
                prop_assert_eq!(res, Ok(()));
            }
        }

        #[test]
        fn prop_decide_update_envelope_and_policy_invariants(
            tracking in any::<bool>(),
            abi_match in any::<bool>(),
            installed_caps in proptest::collection::btree_set("[a-z]{1,6}", 0..6),
            candidate_caps in proptest::collection::btree_set("[a-z]{1,6}", 0..6),
            migration_ok in any::<bool>(),
            changelog_mode in 0_u8..3,
        ) {
            let author = key(33);
            let mut installed = build_bundle("chess", 1, None, &author).provenance();
            installed.policy = if tracking {
                InstallPolicy::Tracking
            } else {
                InstallPolicy::Pinned
            };
            if !abi_match {
                installed.abi = AbiDescriptor {
                    family: "plaza".to_owned(),
                    version: 99,
                };
            }
            let changelog_opt = match changelog_mode {
                0 => None,
                1 => None,
                _ => Some("Fix endgame draw detection"),
            };
            let candidate = build_bundle("chess", 2, changelog_opt, &author);
            let migration = if migration_ok {
                MigrationProbe::Passed
            } else {
                MigrationProbe::Failed("incompatible state".to_owned())
            };

            let decision = decide_update(
                &installed,
                candidate.manifest(),
                RequiredCapabilities {
                    installed: &installed_caps,
                    candidate: &candidate_caps,
                },
                &migration,
            )
            .unwrap();

            let expected_added: BTreeSet<String> = candidate_caps
                .difference(&installed_caps)
                .cloned()
                .collect();
            let mut expected_terms: Vec<&'static str> = Vec::new();
            if !abi_match {
                expected_terms.push("abi_change");
            }
            if !expected_added.is_empty() {
                expected_terms.push("capability_widening");
            }
            if !migration_ok {
                expected_terms.push("migration_failure");
            }

            let summary = decision.summary();
            let actual_terms: Vec<&'static str> =
                summary.breaches.iter().map(EnvelopeBreach::term).collect();
            prop_assert_eq!(actual_terms, expected_terms.clone());
            prop_assert_eq!(summary.policy, installed.policy);
            prop_assert_eq!(&summary.from, &installed.program);
            prop_assert_eq!(&summary.to, &candidate.identity());

            let expected_changelog = match changelog_mode {
                2 => "Fix endgame draw detection",
                _ => NO_CHANGELOG,
            };
            prop_assert_eq!(summary.changelog.as_str(), expected_changelog);

            if tracking && expected_terms.is_empty() {
                prop_assert!(matches!(decision, UpdateDecision::Applies(_)));
            } else {
                prop_assert!(matches!(decision, UpdateDecision::ApprovalRequired(_)));
            }

            let after = updated_install_record(&installed, &candidate);
            prop_assert_eq!(after.policy, installed.policy);
            prop_assert_eq!(after.program, candidate.identity());
        }

        #[test]
        fn prop_update_summary_json_round_trip(
            tracking in any::<bool>(),
            abi_changed in any::<bool>(),
            added_caps in proptest::collection::btree_set("[a-z0-9.:-]{1,10}", 0..4),
            mig_failed in any::<bool>(),
            changelog in "[a-zA-Z0-9 ._-]{1,32}",
        ) {
            let author = key(44);
            let from = build_bundle("chess", 1, None, &author).identity();
            let to = build_bundle("chess", 2, None, &author).identity();
            let mut breaches = Vec::new();
            if abi_changed {
                breaches.push(EnvelopeBreach::AbiChanged {
                    from: AbiDescriptor::plaza_v1(),
                    to: AbiDescriptor {
                        family: "plaza".to_owned(),
                        version: 2,
                    },
                });
            }
            if !added_caps.is_empty() {
                breaches.push(EnvelopeBreach::CapabilitiesWidened { added: added_caps });
            }
            if mig_failed {
                breaches.push(EnvelopeBreach::MigrationFailed {
                    reason: "rollback".to_owned(),
                });
            }
            let summary = UpdateSummary {
                from,
                to,
                changelog,
                policy: if tracking {
                    InstallPolicy::Tracking
                } else {
                    InstallPolicy::Pinned
                },
                breaches,
            };
            let json = serde_json::to_string(&summary).unwrap();
            let decoded: UpdateSummary = serde_json::from_str(&json).unwrap();
            prop_assert_eq!(decoded, summary);
        }

        #[test]
        fn prop_discover_sorted_deduplicated_and_policy_invariant(
            items in proptest::collection::vec((1_u64..=10, any::<bool>(), any::<bool>()), 1..10),
        ) {
            let author = key(55);
            let mut tracking_install = build_bundle("chess", 4, None, &author).provenance();
            tracking_install.policy = InstallPolicy::Tracking;
            let mut pinned_install = tracking_install.clone();
            pinned_install.policy = InstallPolicy::Pinned;

            let mut offered = Vec::with_capacity(items.len());
            let mut expected_tampered_positions = Vec::new();
            for (pos, (ver, same_name, tamper)) in items.iter().copied().enumerate() {
                let name = if same_name { "chess" } else { "go" };
                let mut record = build_bundle(name, ver, None, &author).record();
                if tamper {
                    record.manifest.push(' ');
                    expected_tampered_positions.push(pos);
                }
                offered.push(record);
            }

            let d_tracking = discover(&tracking_install, &offered);
            let d_pinned = discover(&pinned_install, &offered);
            prop_assert_eq!(&d_tracking, &d_pinned);

            let unverified_positions: Vec<usize> =
                d_tracking.unverified.iter().map(|(pos, _)| *pos).collect();
            prop_assert_eq!(unverified_positions, expected_tampered_positions);

            for window in d_tracking.candidates.windows(2) {
                let ord = window[0]
                    .version
                    .cmp(&window[1].version)
                    .then_with(|| window[0].content_hash.cmp(&window[1].content_hash));
                prop_assert!(ord.is_lt());
            }
            for cand in &d_tracking.candidates {
                prop_assert!(tracking_install.program.same_channel(cand));
                prop_assert!(cand.version > tracking_install.program.version);
            }
        }

        #[test]
        fn prop_http_fetch_capabilities_bijection(
            entries in proptest::collection::vec("[a-z0-9.-]{1,12}", 0..8),
        ) {
            prop_assert!(http_fetch_capabilities(None).is_empty());
            let sources: Vec<HttpFetchSource> = entries
                .iter()
                .map(|entry| HttpFetchSource {
                    entry: entry.clone(),
                    capture_lifetime_ms: None,
                })
                .collect();
            let expected: BTreeSet<String> = entries
                .iter()
                .map(|entry| format!("http.fetch:{entry}"))
                .collect();
            prop_assert_eq!(http_fetch_capabilities(Some(&sources)), expected);
        }
    }
}
