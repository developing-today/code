//! Data-coupled versus viewport-only `Embed`, and fail-closed admission of
//! unannotated providers (#22958; Track G §4.1–4.4, research supplement
//! `doc/2026-12-11T11-20-00Z_research_supplement-purity-lattice-embed-integrate`).
//!
//! [`crate::composition_purity::evaluate_dual_vector`] already keeps a host's
//! purity when it embeds a child and escalates to full integration when the
//! two share a writable channel. This module names the two kinds of embed the
//! supplement's matrix distinguishes and says what each owes the user:
//!
//! | Embed kind | Data flow | Host reducer purity | Disclosure |
//! | --- | --- | --- | --- |
//! | [`EmbedKind::DataCoupled`] | host → child data, child → host events, or both | host ⊔ child | one merged set, plus an exfiltration warning when host data reaches a child with network egress |
//! | [`EmbedKind::ViewportOnly`] | none: an isolated pane | host's own level | host and child disclosed separately, the child in its own pane badge |
//!
//! Any coupling direction joins the levels, because either breaks the host's
//! deterministic replay or lets the host's data leave with the child. A
//! coupling the caller did not declare but the profiles imply (a shared
//! clipboard, a parent bridge capability) makes the embed data-coupled too,
//! as `evaluate_dual_vector` already detects.
//!
//! **Fail-closed top.** A capability name with no manifest in the provider
//! registry is unannotated: its level is already
//! [`PurityLevel::UnscopedImpure`], and this module also refuses to admit the
//! embed until each such name is explicitly waived. An uncertified scan
//! (dynamic capability construction) cannot be waived name by name and is
//! refused outright. A waiver admits the embed; it never lowers the level.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

use crate::composition_purity::{
    CapabilityProfile, CompositionMode, EmbedBreach, WorldPurityVector, evaluate_dual_vector,
    profile_purity_level,
};
use crate::world_caps::{ProviderRegistry, PurityLevel};

/// The direction data moves across a declared embed channel.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CouplingDirection {
    /// The host passes its own state (props, secrets) into the child.
    HostToChild,
    /// The child's output or events feed the host's reducer.
    ChildToHost,
    /// Both ways, as with a shared writable channel.
    Both,
}

impl CouplingDirection {
    /// Whether host data reaches the child along this direction.
    #[must_use]
    pub const fn carries_host_data(self) -> bool {
        matches!(self, Self::HostToChild | Self::Both)
    }
}

/// One declared data channel between an embedding host and its child.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EmbedChannel {
    /// The channel's name (for example `props.selection` or `events.click`).
    pub name: String,
    /// Which way data moves along it.
    pub direction: CouplingDirection,
}

impl EmbedChannel {
    /// A channel named `name` moving data `direction`.
    #[must_use]
    pub fn new(name: &str, direction: CouplingDirection) -> Self {
        Self {
            name: name.to_owned(),
            direction,
        }
    }
}

/// Which row of the supplement's matrix an embed falls in.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EmbedKind {
    /// An isolated pane: no state passes either way.
    ViewportOnly,
    /// Data passes across the boundary, declared or implied.
    DataCoupled,
}

/// What the user is shown before the embed runs.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "shape", rename_all = "snake_case", deny_unknown_fields)]
pub enum EmbedDisclosure {
    /// Viewport-only: the host's capabilities, and the child's in its own
    /// pane badge.
    Separate {
        /// The host's own capabilities.
        host: CapabilityProfile,
        /// The child's capabilities, disclosed in the child's pane.
        child: CapabilityProfile,
    },
    /// Data-coupled: one merged capability set.
    Union {
        /// The union of host and child capabilities.
        merged: CapabilityProfile,
    },
}

/// Host data that reaches a child able to send it off the device.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExfiltrationWarning {
    /// The channel carrying host data into the child.
    pub channel: String,
    /// The child's purity level.
    pub child_level: PurityLevel,
    /// The child's capabilities at or above [`PurityLevel::L5FetchImpure`].
    pub egress_capabilities: BTreeSet<String>,
}

/// Why an embed is not admitted.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "reason", rename_all = "snake_case", deny_unknown_fields)]
pub enum EmbedRefusal {
    /// Capability names with no manifest in the registry, not waived.
    UnannotatedProviders {
        /// The unwaived names.
        names: BTreeSet<String>,
    },
    /// The host's or child's capability scan was not certified.
    UncertifiedScan {
        /// Which side's scan: `host` or `child`.
        side: String,
    },
}

/// The evaluation of one host embedding one child.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EmbedEvaluation {
    /// Viewport-only or data-coupled.
    pub kind: EmbedKind,
    /// Purity of the host's own reducer after the embed.
    pub host_reducer_level: PurityLevel,
    /// The child's own purity level.
    pub child_level: PurityLevel,
    /// Least upper bound of host and child.
    pub envelope_level: PurityLevel,
    /// What to show the user.
    pub disclosure: EmbedDisclosure,
    /// Host data reaching a child with network egress.
    pub exfiltration_warnings: Vec<ExfiltrationWarning>,
    /// Every unannotated capability name on either side, waived or not.
    pub unannotated: BTreeSet<String>,
    /// Reasons the embed is refused; empty when it is admitted.
    pub refusals: Vec<EmbedRefusal>,
    /// The underlying dual-vector result, with its breach list.
    pub vector: WorldPurityVector,
}

impl EmbedEvaluation {
    /// Whether the embed may run.
    #[must_use]
    pub const fn admitted(&self) -> bool {
        self.refusals.is_empty()
    }
}

/// Capability names in `profile` with no manifest in `registry`.
#[must_use]
pub fn unannotated_names(
    profile: &CapabilityProfile,
    registry: &ProviderRegistry,
) -> BTreeSet<String> {
    profile
        .all()
        .into_iter()
        .filter(|name| registry.get(name).is_none())
        .collect()
}

/// Evaluate `host` embedding `child` with the declared `channels`.
///
/// `waived` names unannotated capabilities the operator has explicitly
/// waived for admission; their level stays at the fail-closed top.
#[must_use]
pub fn evaluate_embed(
    host: &CapabilityProfile,
    child: &CapabilityProfile,
    channels: &[EmbedChannel],
    waived: &BTreeSet<String>,
    registry: &ProviderRegistry,
) -> EmbedEvaluation {
    let coupled: BTreeSet<String> = channels
        .iter()
        .filter(|channel| !channel.name.is_empty())
        .map(|channel| channel.name.clone())
        .collect();
    let vector = evaluate_dual_vector(CompositionMode::Embed, host, child, &coupled, registry);
    let child_level = profile_purity_level(child, registry);
    let kind = if vector.escalated_to_integrate {
        EmbedKind::DataCoupled
    } else {
        EmbedKind::ViewportOnly
    };

    // Host data reaching the child: declared host-to-child channels and
    // every shared writable channel, declared or implied.
    let mut host_data_channels: BTreeSet<String> = channels
        .iter()
        .filter(|channel| !channel.name.is_empty() && channel.direction.carries_host_data())
        .map(|channel| channel.name.clone())
        .collect();
    for breach in &vector.breaches {
        if let EmbedBreach::SharedWritableChannel { channel } = breach {
            if !coupled.contains(channel) {
                host_data_channels.insert(channel.clone());
            }
        }
    }
    let egress_capabilities: BTreeSet<String> = child
        .all()
        .into_iter()
        .filter(|name| registry.min_purity_level_for_name(name) >= PurityLevel::L5FetchImpure)
        .collect();
    let exfiltration_warnings = if egress_capabilities.is_empty() {
        Vec::new()
    } else {
        host_data_channels
            .into_iter()
            .map(|channel| ExfiltrationWarning {
                channel,
                child_level,
                egress_capabilities: egress_capabilities.clone(),
            })
            .collect()
    };

    let disclosure = match kind {
        EmbedKind::ViewportOnly => EmbedDisclosure::Separate {
            host: host.clone(),
            child: child.clone(),
        },
        EmbedKind::DataCoupled => EmbedDisclosure::Union {
            merged: vector.envelope_profile.clone(),
        },
    };

    let mut unannotated = unannotated_names(host, registry);
    unannotated.extend(unannotated_names(child, registry));
    let mut refusals = Vec::new();
    for (side, profile) in [("host", host), ("child", child)] {
        if !profile.certified {
            refusals.push(EmbedRefusal::UncertifiedScan {
                side: side.to_owned(),
            });
        }
    }
    let unwaived: BTreeSet<String> = unannotated.difference(waived).cloned().collect();
    if !unwaived.is_empty() {
        refusals.push(EmbedRefusal::UnannotatedProviders { names: unwaived });
    }

    EmbedEvaluation {
        kind,
        host_reducer_level: vector.self_level,
        child_level,
        envelope_level: vector.envelope_level,
        disclosure,
        exfiltration_warnings,
        unannotated,
        refusals,
        vector,
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;
    use crate::world_caps::PROVIDER_REGISTRY;

    fn profile(names: &[&str]) -> CapabilityProfile {
        let names: BTreeSet<String> = names.iter().map(|name| (*name).to_owned()).collect();
        CapabilityProfile::from_names(&PROVIDER_REGISTRY, &names)
    }

    fn none() -> BTreeSet<String> {
        BTreeSet::new()
    }

    /// Oracle (supplement matrix, viewport row): a pure layout host showing a
    /// fetching child in an isolated pane keeps its own level, and the user
    /// sees the child's capabilities separately.
    #[test]
    fn a_viewport_only_embed_keeps_the_host_level_and_discloses_separately() {
        let host = profile(&["layout.self", "embed.slot"]);
        let child = profile(&["http.fetch", "Ui"]);
        let eval = evaluate_embed(&host, &child, &[], &none(), &PROVIDER_REGISTRY);
        assert_eq!(eval.kind, EmbedKind::ViewportOnly);
        assert_eq!(eval.host_reducer_level, PurityLevel::L1Pure);
        assert_eq!(eval.child_level, PurityLevel::L5FetchImpure);
        assert_eq!(eval.envelope_level, PurityLevel::L5FetchImpure);
        assert_eq!(
            eval.disclosure,
            EmbedDisclosure::Separate {
                host: host.clone(),
                child: child.clone()
            }
        );
        assert!(eval.exfiltration_warnings.is_empty());
        assert!(eval.admitted());
    }

    /// Oracle (data-coupled row): each coupling direction joins the host's
    /// level with the child's and merges the disclosure; only directions
    /// that carry host data into a child with egress warn.
    #[test]
    fn every_coupling_direction_joins_and_only_host_data_warns() {
        let host = profile(&["layout.self", "kv.get"]);
        let child = profile(&["http.fetch"]);
        for (direction, warns) in [
            (CouplingDirection::HostToChild, true),
            (CouplingDirection::ChildToHost, false),
            (CouplingDirection::Both, true),
        ] {
            let channels = [EmbedChannel::new("props.selection", direction)];
            let eval = evaluate_embed(&host, &child, &channels, &none(), &PROVIDER_REGISTRY);
            assert_eq!(eval.kind, EmbedKind::DataCoupled, "{direction:?}");
            assert_eq!(eval.host_reducer_level, PurityLevel::L5FetchImpure);
            assert_eq!(eval.envelope_level, PurityLevel::L5FetchImpure);
            assert_eq!(
                eval.disclosure,
                EmbedDisclosure::Union {
                    merged: host.upsert(&child)
                }
            );
            assert_eq!(
                !eval.exfiltration_warnings.is_empty(),
                warns,
                "{direction:?}"
            );
            if warns {
                let warning = &eval.exfiltration_warnings[0];
                assert_eq!(warning.channel, "props.selection");
                assert_eq!(
                    warning.egress_capabilities,
                    BTreeSet::from(["http.fetch".to_owned()])
                );
            }
            assert!(eval.admitted());
        }
    }

    /// Oracle: host data reaching a child with no egress joins the levels
    /// but raises no exfiltration warning.
    #[test]
    fn a_child_without_egress_draws_no_warning() {
        let host = profile(&["layout.self"]);
        let child = profile(&["kv.set"]);
        let channels = [EmbedChannel::new(
            "props.doc",
            CouplingDirection::HostToChild,
        )];
        let eval = evaluate_embed(&host, &child, &channels, &none(), &PROVIDER_REGISTRY);
        assert_eq!(eval.kind, EmbedKind::DataCoupled);
        assert_eq!(eval.host_reducer_level, PurityLevel::L4GraphContained);
        assert!(eval.exfiltration_warnings.is_empty());
    }

    /// Oracle: a coupling the profiles imply — host and child both holding
    /// the clipboard — makes an undeclared embed data-coupled and, with a
    /// fetching child, warns on the clipboard channel.
    #[test]
    fn an_implied_shared_clipboard_is_a_data_coupling() {
        let host = profile(&["clipboard.write"]);
        let child = profile(&["clipboard.read", "http.fetch"]);
        let eval = evaluate_embed(&host, &child, &[], &none(), &PROVIDER_REGISTRY);
        assert_eq!(eval.kind, EmbedKind::DataCoupled);
        assert_eq!(eval.host_reducer_level, PurityLevel::L5FetchImpure);
        assert_eq!(eval.exfiltration_warnings.len(), 1);
        assert_eq!(eval.exfiltration_warnings[0].channel, "clipboard");
    }

    /// Oracle (fail-closed top): a name with no manifest sits at the top
    /// level and refuses admission until waived; the waiver admits the
    /// embed without lowering any level.
    #[test]
    fn an_unannotated_provider_is_top_and_refused_until_waived() {
        let host = profile(&["layout.self"]);
        let child = profile(&["Ui", "telepathy.read"]);
        let eval = evaluate_embed(&host, &child, &[], &none(), &PROVIDER_REGISTRY);
        assert_eq!(eval.child_level, PurityLevel::UnscopedImpure);
        assert_eq!(eval.host_reducer_level, PurityLevel::L1Pure);
        assert_eq!(
            eval.unannotated,
            BTreeSet::from(["telepathy.read".to_owned()])
        );
        assert_eq!(
            eval.refusals,
            vec![EmbedRefusal::UnannotatedProviders {
                names: BTreeSet::from(["telepathy.read".to_owned()])
            }]
        );
        assert!(!eval.admitted());

        let waived = BTreeSet::from(["telepathy.read".to_owned()]);
        let eval = evaluate_embed(&host, &child, &[], &waived, &PROVIDER_REGISTRY);
        assert!(eval.admitted());
        assert_eq!(eval.child_level, PurityLevel::UnscopedImpure);
        assert_eq!(eval.envelope_level, PurityLevel::UnscopedImpure);
    }

    /// Oracle: an uncertified scan is refused and cannot be waived by name.
    #[test]
    fn an_uncertified_scan_is_refused_whatever_is_waived() {
        let host = profile(&["layout.self"]);
        let mut child = profile(&["Ui"]);
        child.certified = false;
        let waived = BTreeSet::from(["Ui".to_owned(), "<unknown>".to_owned()]);
        let eval = evaluate_embed(&host, &child, &[], &waived, &PROVIDER_REGISTRY);
        assert_eq!(
            eval.refusals,
            vec![EmbedRefusal::UncertifiedScan {
                side: "child".to_owned()
            }]
        );
        assert_eq!(eval.child_level, PurityLevel::UnscopedImpure);
    }

    /// Oracle: the reported levels keep the lattice invariant host ≤
    /// envelope and child ≤ envelope for every mix of the sample profiles
    /// and coupling directions.
    #[test]
    fn levels_keep_the_lattice_invariant() {
        let samples = [
            profile(&[]),
            profile(&["layout.self"]),
            profile(&["kv.get", "time.now"]),
            profile(&["http.fetch"]),
            profile(&["layout.inspect.page"]),
            profile(&["ipc.call"]),
            profile(&["mystery.cap"]),
        ];
        let directions = [
            None,
            Some(CouplingDirection::HostToChild),
            Some(CouplingDirection::ChildToHost),
            Some(CouplingDirection::Both),
        ];
        for host in &samples {
            for child in &samples {
                for direction in directions {
                    let channels: Vec<EmbedChannel> = direction
                        .map(|d| EmbedChannel::new("c", d))
                        .into_iter()
                        .collect();
                    let eval = evaluate_embed(host, child, &channels, &none(), &PROVIDER_REGISTRY);
                    assert!(eval.host_reducer_level <= eval.envelope_level);
                    assert!(eval.child_level <= eval.envelope_level);
                    assert!(
                        profile_purity_level(host, &PROVIDER_REGISTRY) <= eval.host_reducer_level
                    );
                    if direction.is_some() {
                        assert_eq!(eval.kind, EmbedKind::DataCoupled);
                        assert_eq!(eval.host_reducer_level, eval.envelope_level);
                    }
                }
            }
        }
    }

    /// Oracle: an evaluation survives a JSON round trip unchanged, so it
    /// can be carried to the preflight surface.
    #[test]
    fn an_evaluation_round_trips_through_json() {
        let host = profile(&["layout.self"]);
        let child = profile(&["http.fetch", "odd.cap"]);
        let channels = [EmbedChannel::new("props", CouplingDirection::Both)];
        let eval = evaluate_embed(&host, &child, &channels, &none(), &PROVIDER_REGISTRY);
        let json = serde_json::to_string(&eval).unwrap();
        let back: EmbedEvaluation = serde_json::from_str(&json).unwrap();
        assert_eq!(back, eval);
    }

    #[test]
    fn embed_coupling_serde_types_reject_unknown_fields() {
        let channel = EmbedChannel::new("props", CouplingDirection::Both);
        let mut channel_val = serde_json::to_value(&channel).unwrap();
        assert_eq!(
            serde_json::from_value::<EmbedChannel>(channel_val.clone()).unwrap(),
            channel
        );
        channel_val
            .as_object_mut()
            .unwrap()
            .insert("unexpected".to_owned(), serde_json::json!(true));
        assert!(serde_json::from_value::<EmbedChannel>(channel_val).is_err());

        let host = profile(&["layout.self"]);
        let child = profile(&["http.fetch", "odd.cap"]);
        let channels = [EmbedChannel::new("props", CouplingDirection::Both)];
        let eval = evaluate_embed(&host, &child, &channels, &none(), &PROVIDER_REGISTRY);

        let mut eval_val = serde_json::to_value(&eval).unwrap();
        assert_eq!(
            serde_json::from_value::<EmbedEvaluation>(eval_val.clone()).unwrap(),
            eval
        );
        eval_val
            .as_object_mut()
            .unwrap()
            .insert("bypass_preflight".to_owned(), serde_json::json!(true));
        assert!(serde_json::from_value::<EmbedEvaluation>(eval_val).is_err());

        let mut disclosure_val = serde_json::to_value(&eval.disclosure).unwrap();
        disclosure_val
            .as_object_mut()
            .unwrap()
            .insert("shadow_cap".to_owned(), serde_json::json!("*"));
        assert!(serde_json::from_value::<EmbedDisclosure>(disclosure_val).is_err());

        let warning = eval.exfiltration_warnings.first().unwrap();
        let mut warning_val = serde_json::to_value(warning).unwrap();
        warning_val
            .as_object_mut()
            .unwrap()
            .insert("suppressed".to_owned(), serde_json::json!(true));
        assert!(serde_json::from_value::<ExfiltrationWarning>(warning_val).is_err());

        let refusal = eval.refusals.first().unwrap();
        let mut refusal_val = serde_json::to_value(refusal).unwrap();
        refusal_val
            .as_object_mut()
            .unwrap()
            .insert("waived".to_owned(), serde_json::json!(true));
        assert!(serde_json::from_value::<EmbedRefusal>(refusal_val).is_err());
    }
}
